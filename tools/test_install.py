"""install.sh's decisions, asked of the script itself, sourced."""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "install.sh"


def bash(code, *arguments):
    return subprocess.run(["bash", "-c", f'source "{SCRIPT}"\n{code}', "bash", *map(str, arguments)],
                          capture_output=True, text=True, check=False)


# Nothing of install_server touches the machine: what changes it is replaced, curl is noted.
STUBBED = """
install_package() { :; }
as_root() { :; }
curl() { printf '%s\\n' "${!#}"; printf '%s\\n' "${!#}" >> "$FLOW_TMP/asked"; }
FLOW_TMP=$1
FLOW_ENV=/nonexistent
"""


# Not ASCII, and yet in [0-9] or [A-F] for bash in most languages.
LOOKALIKES = ("\u00e9", "\u0661", "\uff11", "\uff41", "\u00bd")


def locale_that_mistakes_them():
    installed = subprocess.run(["locale", "-a"], capture_output=True, text=True, check=False)
    for name in installed.stdout.split():
        done = subprocess.run(["bash", "-c", 'LC_ALL=$1; [[ $2 =~ ^[0-9A-Fa-f]$ ]]', "bash", name,
                               LOOKALIKES[0]], capture_output=True, check=False)
        if done.returncode == 0:
            return name
    return None


class Install(unittest.TestCase):
    def test_a_component_and_its_options_are_read(self):
        done = bash('parse_arguments server --host ::1 --port 9000; echo "$component $host $port"')
        self.assertEqual(done.stdout, "server ::1 9000\n", done.stderr)

    def test_what_it_cannot_read_is_refused_before_anything(self):
        for arguments in ("", "sreveur", "server client", "server --port 70000",
                          "server --port eighty", "server --host 'a;b'", "server --host"):
            done = bash(f"parse_arguments {arguments}")
            self.assertNotEqual(done.returncode, 0, arguments)

    def test_a_port_the_service_cannot_open_is_refused(self):
        # Below 1024 the flow account may not open it, and only /health would say so.
        for port in ("1", "80", "1023", "65536"):
            done = bash(f"parse_arguments server --port {port}")
            self.assertNotEqual(done.returncode, 0, port)
            self.assertIn("--port : ", done.stderr, port)
        for port in ("1024", "65535"):
            done = bash(f'parse_arguments server --port {port}; echo "$port"')
            self.assertEqual(done.stdout, f"{port}\n", done.stderr)

    def test_a_port_kept_from_an_earlier_installation_is_judged_again(self):
        with tempfile.TemporaryDirectory() as scratch:
            settings = pathlib.Path(scratch) / "server.env"
            ask = 'FLOW_ENV=$1; port=$2; choose_port; printf "%s" "$port"'
            settings.write_text("FLOW_PORT=9000\n", encoding="utf-8")
            self.assertEqual(bash(ask, settings, "").stdout, "9000")
            # What is typed replaces what is kept, however wrong that was.
            settings.write_text("FLOW_PORT=80\n", encoding="utf-8")
            self.assertEqual(bash(ask, settings, "9001").stdout, "9001")
            for kept in ("80", "eighty", "9000\r", "70000"):
                settings.write_text(f"FLOW_PORT={kept}\n", encoding="utf-8")
                done = bash(ask, settings, "")
                self.assertNotEqual(done.returncode, 0, repr(kept))
                self.assertIn(f"FLOW_PORT ({settings}) : ", done.stderr, repr(kept))
                self.assertNotIn("\r", done.stderr)

    @unittest.skipUnless(shutil.which("apt-get"), "install.sh stops before without apt")
    def test_a_kept_port_refused_stops_the_installer_before_any_package(self):
        with tempfile.TemporaryDirectory() as scratch:
            settings = pathlib.Path(scratch) / "server.env"
            settings.write_text("FLOW_PORT=80\n", encoding="utf-8")
            done = bash("FLOW_ENV=$1; obtain_packages() { echo obtained; }\nmain server",
                        settings)
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("FLOW_PORT", done.stderr)
        self.assertNotIn("obtained", done.stdout)

    def test_an_address_the_server_cannot_read_is_refused(self):
        for host in ("1.2.3", "999.1.1.1", "01.2.3.4", "1.2.3.4.5", "abc", "...", "1:2", "[::1]",
                     "1:2:3:4:5:6:7:8:9", "1:2:3:4:5:6:7:8:", "::::::::", "1:2:3", "1::2::3",
                     ":::", "1:2:3:4:5:6:7::8", "::12345", "::256.0.0.1", "::1.2.3.4:5",
                     "1:2:3:4:5:6:7:1.2.3.4", "1.2.3.4::", "::1%lo", "::1\n"):
            done = bash('parse_arguments server --host "$1"', host)
            self.assertNotEqual(done.returncode, 0, host)
            self.assertIn("--host : ", done.stderr, host)
        for host in ("0.0.0.0", "192.168.1.255", "::", "::1", "fe80::1", "::ffff:10.0.0.1",
                     "1:2:3:4:5:6:7::", "::2:3:4:5:6:7:8", "1:2:3:4:5:6:7:8",
                     "1:2:3:4:5:6:1.2.3.4", "::2:3:4:5:6:1.2.3.4"):
            done = bash('parse_arguments server --host "$1"; echo "$host"', host)
            self.assertEqual(done.stdout, f"{host}\n", done.stderr)

    def test_a_digit_of_another_script_is_refused(self):
        name = locale_that_mistakes_them()
        if name is None:
            self.skipTest("no locale here takes them for digits")
        for sign in LOOKALIKES:
            for ask, given in (("check_host", f"::{sign}"), ("check_host", f"{sign}.2.3.4"),
                               ("check_port", f"1{sign}00")):
                done = bash(f'LC_ALL={name}; {ask} "$1" given', given)
                self.assertNotEqual(done.returncode, 0, given)
                self.assertIn("given : ", done.stderr, given)

    def test_an_address_kept_from_an_earlier_installation_is_judged_again(self):
        with tempfile.TemporaryDirectory() as scratch:
            settings = pathlib.Path(scratch) / "server.env"
            ask = 'FLOW_ENV=$1; host=$2; choose_host; printf "%s" "$host"'
            self.assertEqual(bash(ask, settings, "").stdout, "127.0.0.1")
            settings.write_text("FLOW_HOST=::1\n", encoding="utf-8")
            self.assertEqual(bash(ask, settings, "").stdout, "::1")
            settings.write_text('FLOW_HOST="0.0.0.0"\n', encoding="utf-8")
            self.assertEqual(bash(ask, settings, "::").stdout, "::")
            done = bash(ask, settings, "")
            self.assertNotEqual(done.returncode, 0)
            self.assertIn(f"FLOW_HOST ({settings}) : ", done.stderr)

    @unittest.skipUnless(shutil.which("apt-get") and os.path.isdir("/run/systemd/system"),
                         "the service is asked only where there is systemd")
    def test_without_curl_nothing_is_built_or_installed(self):
        # Every step that would change something is replaced: a missing check installs nothing.
        done = bash("""FLOW_ENV=/nonexistent
            obtain_packages() { echo obtained; }
            install_server() { :; }
            as_root() { :; }
            command() { [[ $2 != curl ]]; }
            main server""")
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("curl", done.stderr)
        self.assertNotIn("obtained", done.stdout)

    def test_the_service_is_asked_directly_and_not_for_ever(self):
        done = bash("""curl() { [[ " $* " == *" --noproxy * "* && " $* " == *" --max-time "* ]]; }
            sleep() { :; }
            check_health 127.0.0.1 8482""")
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_the_settings_say_the_address_the_server_reads(self):
        done = bash("render_server_env 127.0.0.1 8482")
        self.assertIn("FLOW_HOST=127.0.0.1\nFLOW_PORT=8482\n", done.stdout)

    def test_the_service_runs_the_packaged_server_as_its_own_account(self):
        unit = bash("render_server_unit").stdout
        for line in ("User=flow\n", "ExecStart=/usr/bin/flow-server serve\n",
                     "EnvironmentFile=/etc/flow/server.env\n", "ProtectSystem=strict\n",
                     "CapabilityBoundingSet=\n", "ProtectKernelLogs=yes\n",
                     "ProtectProc=invisible\n", "SystemCallArchitectures=native\n",
                     "Environment=FLOW_DATA=/var/lib/flow\n", "StateDirectory=flow\n",
                     "StateDirectoryMode=0700\n", "UMask=0077\n",
                     "RestartPreventExitStatus=78\n"):
            self.assertIn(line, unit)

    def test_a_server_built_from_the_sources_gets_a_compiler_for_musl(self):
        with tempfile.TemporaryDirectory() as root:
            for part in ("server", "desktop", "tools"):
                pathlib.Path(root, part).mkdir()
            build = pathlib.Path(root, "tools/build_debs.sh")
            build.write_text("#!/bin/sh\n", encoding="utf-8")
            build.chmod(0o755)
            code = 'FLOW_ROOT=$1 FLOW_TMP=$1 component=$2 with_dependencies=$3\n' \
                   'as_root() { echo "$*"; }\nobtain_packages'
            for component, wanted, installed in (("server", 1, True), ("server", 0, False),
                                                 ("client", 1, False)):
                done = bash(code, root, component, wanted)
                self.assertEqual(done.returncode, 0, done.stderr)
                self.assertEqual("apt-get install -y musl-tools\n" in done.stdout, installed,
                                 (component, wanted))


class Releases(unittest.TestCase):
    def test_a_release_without_a_package_of_the_application_is_refused_before_any_download(self):
        for component in ("client", "all"):
            done = bash(f"component={component}; this_release() {{ printf debian13; }}\n"
                        "curl() { echo asked; }; download_release /nonexistent")
            self.assertNotEqual(done.returncode, 0, component)
            self.assertIn("aucun paquet de l’application pour debian13", done.stderr)
            self.assertNotIn("asked", done.stdout)

    def test_no_package_of_the_application_is_asked_for_on_arm(self):
        for component in ("client", "all"):
            done = bash(f"component={component}; uname() {{ printf aarch64; }}\n"
                        "curl() { echo asked; }; download_release /nonexistent")
            self.assertNotEqual(done.returncode, 0, component)
            self.assertIn("aucun paquet de l’application pour aarch64", done.stderr)
            self.assertNotIn("asked", done.stdout)

    def test_the_package_of_this_release_is_taken_among_several(self):
        with tempfile.TemporaryDirectory() as folder:
            for release in ("ubuntu24.04", "ubuntu26.04"):
                pathlib.Path(folder, f"flow-desktop_0.1.0_{release}_amd64.deb").touch()
            pathlib.Path(folder, "flow-server_0.1.0_amd64.deb").touch()
            code = 'packages_dir=$1; as_root() { printf "%s\\n" "${!#}"; }\n'
            done = bash(code + "install_package flow-desktop ubuntu26.04; install_package flow-server",
                        folder)
            self.assertEqual([pathlib.Path(line).name for line in done.stdout.split()],
                             ["flow-desktop_0.1.0_ubuntu26.04_amd64.deb",
                              "flow-server_0.1.0_amd64.deb"], done.stderr)
            done = bash(code + "install_package flow-desktop ubuntu22.04", folder)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn("pour ubuntu22.04", done.stderr)


class Media(unittest.TestCase):
    def setUp(self):
        # Not in /tmp, which the installer refuses, nor beside the sources, which may be there.
        cache = pathlib.Path.home() / ".cache"
        cache.mkdir(exist_ok=True)
        scratch = tempfile.TemporaryDirectory(dir=cache, prefix="flow-test-media-")
        self.addCleanup(scratch.cleanup)
        self.scratch = pathlib.Path(os.path.realpath(scratch.name))

    def folder(self, name):
        folder = self.scratch / name
        folder.mkdir()
        return folder

    def chosen(self, given):
        # Never the settings of the machine that runs the tests.
        return bash('FLOW_ENV=/nonexistent; media=$1; choose_media; printf "%s" "$media"', given)

    def assert_refused(self, done, given):
        self.assertNotEqual(done.returncode, 0, repr(given))
        self.assertIn("Flow : ", done.stderr, repr(given))

    def test_the_folder_is_read_from_the_arguments(self):
        done = bash('parse_arguments all --media "/a b"; echo "$media"')
        self.assertEqual(done.stdout, "/a b\n", done.stderr)

    def test_a_folder_given_to_the_application_alone_is_refused(self):
        for arguments in ("client --media /srv", "server --media", "server --media ''"):
            self.assert_refused(bash(f"parse_arguments {arguments}"), arguments)

    def test_a_folder_is_taken_as_its_real_path(self):
        folder = self.folder("my films é")
        link = self.scratch / "link"
        link.symlink_to(folder)
        done = self.chosen(link)
        self.assertEqual(done.stdout, str(folder), done.stderr)

    def test_only_an_existing_folder_by_its_absolute_path_is_taken(self):
        file = self.scratch / "a-file"
        file.touch()
        for given in ("tools", self.scratch / "gone", file):
            self.assert_refused(self.chosen(given), given)

    def test_a_name_systemd_would_read_otherwise_is_refused(self):
        for name in ('a"b', "a'b", "a\\b", "a%b", "a:b", "a\nb", "a\tb", "a\x1bb", "a\x7fb", "a\x9bb",
                     "ends ", "ends\n"):
            folder = self.folder(name)
            self.assert_refused(self.chosen(folder), name)
            link = self.scratch / "link"
            link.symlink_to(folder)
            self.assert_refused(self.chosen(link), name)
            link.unlink()
        self.assert_refused(self.chosen(f" {self.scratch}"), "leading space")
        # In the C locale too, often root's, where bash takes U+009B for two ordinary bytes.
        done = bash("LC_ALL=C; check_media_name \"$1\" --media", "/a\x9bb")
        self.assert_refused(done, "U+009B")

    def test_a_folder_that_holds_every_home_is_refused_even_through_a_link(self):
        link = self.scratch / "link"
        link.symlink_to("/home")
        for given in ("/", "//", "/home", "/home/", link):
            done = self.chosen(given)
            self.assert_refused(done, given)
            self.assertIn("trop large", done.stderr, repr(given))
        for given in ("/root", "/run/user"):
            self.assert_refused(self.chosen(given), given)

    def test_a_whole_home_is_refused_but_not_a_folder_in_it(self):
        # What realpath answers is replaced: not every machine has these folders.
        ask = ('FLOW_ENV=/nonexistent; real=$2; '
               'realpath() { if [[ $1 == -ze ]]; then printf "%s\\0" "$real"; '
               'else command realpath "$@"; fi; }\n'
               'media=$1; choose_media; printf "%s" "$media"')
        for real in ("/home/someone", "/run/user/1000"):
            done = bash(ask, self.scratch, real)
            self.assert_refused(done, real)
            self.assertIn("trop large", done.stderr, real)
        for real in ("/home/someone/films", "/run/user/1000/films"):
            done = bash(ask, self.scratch, real)
            self.assertEqual(done.stdout, real, done.stderr)

    def test_a_home_that_is_a_link_is_still_a_home(self):
        # Made up: a machine that keeps one of them elsewhere, and says so when asked.
        linked = ('elsewhere=$2 link=$3; realpath() { if [[ ${!#} == "$link" ]]; then '
                  'echo "$elsewhere"; else command realpath "$@"; fi; }\n')
        ask = linked + 'FLOW_ENV=/nonexistent; media=$1; choose_media; printf "%s" "$media"'
        homes = self.folder("homes")
        films = homes / "someone" / "films"
        films.mkdir(parents=True)
        for link, whole in (("/home", (homes, homes / "someone")), ("/root", (homes,)),
                            ("/run/user", (homes, homes / "someone"))):
            for given in whole:
                done = bash(ask, given, homes, link)
                self.assert_refused(done, (link, given))
                self.assertIn("trop large", done.stderr, link)
            self.assertEqual(bash(ask, films, homes, link).stdout, str(films), link)
            for media, seen in (("/data/homes/a/films", True), ("/data/homes2/films", False)):
                unit = bash(linked + 'render_server_unit "$1"', media, "/data/homes", link).stdout
                hidden = f'\nProtectHome=tmpfs\nBindReadOnlyPaths="{media}"\n'
                self.assertEqual(hidden in unit, seen, (link, unit))

    def test_the_home_of_one_account_kept_elsewhere_is_refused_whole(self):
        # /home/alice is a link, which the accounts name and realpath follows.
        home = self.folder("alice")
        films = home / "films"
        films.mkdir()
        ask = ('elsewhere=$2; realpath() { if [[ ${!#} == /home/alice ]]; then echo "$elsewhere"; '
               'else command realpath "$@"; fi; }\n'
               'getent() { printf "%s\\n" "web:x:33:33::/srv/films:/bin/sh" '
               '"alice:x:1000:1000:Alice:/home/alice:/bin/bash"; }\n'
               'FLOW_ENV=/nonexistent; media=$1; choose_media; printf "%s" "$media"')
        done = bash(ask, home, home)
        self.assert_refused(done, home)
        self.assertIn("trop large", done.stderr)
        self.assertEqual(bash(ask, films, home).stdout, str(films))

    def test_a_name_that_is_not_utf8_is_refused_without_being_repeated(self):
        # The second is a code point above U+10FFFF, which glibc lets through to UTF-8.
        for name in (b"a\xff", b"a\xf4\x90\x80\x80"):
            folder = self.folder(os.fsdecode(name))
            done = self.chosen(folder)
            self.assert_refused(done, folder)
            self.assertIn("UTF-8", done.stderr)

    def test_a_folder_the_service_has_its_own_of_is_refused(self):
        with tempfile.TemporaryDirectory(dir="/tmp") as hidden:
            link = self.scratch / "link"
            link.symlink_to(hidden)
            for given in ("/tmp", "/var/tmp", "/dev", "/dev/shm", hidden, link):
                done = self.chosen(given)
                self.assert_refused(done, given)
                self.assertIn("PrivateTmp", done.stderr, repr(given))

    def test_an_update_keeps_the_folder_and_judges_it_again(self):
        folder = self.folder("films")
        settings = self.scratch / "server.env"
        ask = 'FLOW_ENV=$1; choose_media; printf "%s" "$media"'
        settings.write_text(f"FLOW_MEDIA={folder}\n", encoding="utf-8")
        self.assertEqual(bash(ask, settings).stdout, str(folder))
        self.assertNotIn(str(settings), self.chosen("/home").stderr)
        for kept in ("/home", f"{folder}\r", f'"{folder}"'):
            settings.write_text(f"FLOW_MEDIA={kept}\n", encoding="utf-8")
            done = bash(ask, settings)
            self.assert_refused(done, kept)
            # Nobody typed --media: the message names the file the value comes from.
            self.assertIn(f"FLOW_MEDIA ({settings})", done.stderr, repr(kept))

    @unittest.skipUnless(shutil.which("apt-get"), "install.sh stops before without apt")
    def test_a_folder_refused_stops_the_installer_before_any_package(self):
        done = bash("FLOW_ENV=/nonexistent; obtain_packages() { echo obtained; }\n"
                    "main server --media /home")
        self.assert_refused(done, "/home")
        self.assertNotIn("obtained", done.stdout)

    def test_the_settings_name_the_folder_only_when_there_is_one(self):
        self.assertIn("\nFLOW_MEDIA=/srv/a b\n",
                      bash('render_server_env ::1 1 "/srv/a b"').stdout)
        self.assertNotIn("FLOW_MEDIA", bash('render_server_env ::1 1 ""').stdout)

    def test_a_folder_in_a_home_is_the_only_thing_the_service_sees_there(self):
        for media in ("/home/a/My films", "/root/films", "/run/user/1000/films"):
            unit = bash('render_server_unit "$1"', media).stdout
            self.assertIn(f'\nRequiresMountsFor="{media}"\n', unit)
            self.assertIn(f'\nProtectHome=tmpfs\nBindReadOnlyPaths="{media}"\n', unit)

    def test_a_folder_elsewhere_leaves_the_homes_closed(self):
        for media in ("/srv/films", "/homework/films", "/run/media/a/disk"):
            unit = bash('render_server_unit "$1"', media).stdout
            self.assertIn(f'\nRequiresMountsFor="{media}"\n', unit)
            self.assertIn("\nProtectHome=yes\n", unit)
            self.assertNotIn("BindReadOnlyPaths", unit)

    def test_without_a_folder_the_service_is_as_before(self):
        unit = bash("render_server_unit").stdout
        self.assertIn("\nProtectHome=yes\n", unit)
        self.assertNotIn("RequiresMountsFor", unit)
        self.assertNotIn("BindReadOnlyPaths", unit)

    @unittest.skipUnless(os.path.isdir("/run/systemd/system"), "no systemd here")
    def test_the_installer_asks_for_the_videos_only_when_there_is_a_folder(self):
        for media, asked in (("/srv/films", ["/health", "/videos"]), ("", ["/health"])):
            (self.scratch / "asked").unlink(missing_ok=True)
            done = bash(STUBBED + "host=0.0.0.0 media=$2; install_server", self.scratch, media)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual((self.scratch / "asked").read_text(encoding="utf-8").split(),
                             [f"http://127.0.0.1:8482{path}" for path in asked])
            self.assertIn("serveur démarré sur http://127.0.0.1:8482\n", done.stdout)

    def checked(self, curl, settings=""):
        return bash(f"{settings}\ncurl() {{ {curl}; }}\nmedia=/srv/films; check_videos 0.0.0.0 8482")

    def test_a_folder_the_service_cannot_read_fails_and_says_what_to_do(self):
        done = self.checked("echo 'the server says why'; return 22")
        self.assert_refused(done, "check_videos")
        for said in ("the server says why", "installé", "/srv/films", "droits", "accès", "--media"):
            self.assertIn(said, done.stderr)

    def test_a_damaged_progress_database_is_not_blamed_on_the_folder(self):
        done = self.checked("""echo '{"error":"flow.db cannot be read"}'; return 22""")
        self.assert_refused(done, "check_videos")
        self.assertIn("/var/lib/flow/flow.db", done.stderr)
        self.assertNotIn("--media", done.stderr)

    def test_a_folder_slow_to_answer_is_asked_again_but_not_for_ever(self):
        for unanswered, code, times in ((2, 0, 3), (99, 1, 4)):
            asked = self.scratch / "asked"
            asked.write_text("", encoding="utf-8")
            done = bash("""asked=$1 unanswered=$2 media=/srv/films
                curl() {
                    echo x >> "$asked"
                    (( $(wc -l < "$asked") <= unanswered )) || return 0
                    echo '{"error":"the media folder does not answer"}'
                    return 22
                }
                check_videos 127.0.0.1 8482""", asked, unanswered)
            self.assertEqual(done.returncode, code, done.stderr)
            self.assertEqual(asked.read_text(encoding="utf-8").count("x"), times)
        self.assertIn("does not answer", done.stderr)

    def test_subfolders_the_service_cannot_read_are_named_without_failing(self):
        done = self.checked("""echo '{"videos":[],"skipped":["films","series"]}'""")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn('["films","series"]', done.stderr)

    def test_a_folder_name_cannot_command_the_terminal(self):
        # DEL and U+009B, the one-character form of ESC [: JSON lets both through. Whatever the
        # locale: root's is often C, on a terminal that reads UTF-8.
        for locale in ("C", "C.UTF-8"):
            done = self.checked(f"""echo '{{"videos":[],"skipped":["\x7fé\x9b2J"]}}'""",
                                f"LC_ALL={locale}")
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertIn('["?é?2J"]', done.stderr, locale)

    def test_a_folder_read_whole_warns_of_nothing(self):
        video = r"""{"videos":[{"name":"\\"skipped\\":[\\""}],"skipped":[]}"""
        done = self.checked(f"echo '{video}'")
        self.assertEqual((done.returncode, done.stderr), (0, ""))

    def test_the_request_for_the_videos_gives_up_on_a_dead_mount(self):
        done = self.checked('[[ " $* " == *" --max-time "* ]] || return 22')
        self.assertEqual(done.returncode, 0, done.stderr)


if __name__ == "__main__":
    unittest.main()
