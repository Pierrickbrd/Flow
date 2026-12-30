"""install.sh's decisions, asked of the script itself, sourced."""

import pathlib
import subprocess
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent.parent / "install.sh"


def bash(code):
    return subprocess.run(["bash", "-c", f'source "{SCRIPT}"\n{code}'],
                          capture_output=True, text=True, check=False)


class Install(unittest.TestCase):
    def test_a_component_and_its_options_are_read(self):
        done = bash('parse_arguments server --host ::1 --port 9000; echo "$component $host $port"')
        self.assertEqual(done.stdout, "server ::1 9000\n", done.stderr)

    def test_what_it_cannot_read_is_refused_before_anything(self):
        for arguments in ("", "sreveur", "server client", "server --port 70000",
                          "server --port eighty", "server --host 'a;b'", "server --host"):
            done = bash(f"parse_arguments {arguments}")
            self.assertNotEqual(done.returncode, 0, arguments)

    def test_the_settings_say_the_address_the_server_reads(self):
        done = bash("render_server_env 127.0.0.1 8482")
        self.assertIn("FLOW_HOST=127.0.0.1\nFLOW_PORT=8482\n", done.stdout)

    def test_the_service_runs_the_packaged_server_as_its_own_account(self):
        unit = bash("render_server_unit").stdout
        for line in ("User=flow\n", "ExecStart=/usr/bin/flow-server serve\n",
                     "EnvironmentFile=/etc/flow/server.env\n", "ProtectSystem=strict\n"):
            self.assertIn(line, unit)


if __name__ == "__main__":
    unittest.main()
