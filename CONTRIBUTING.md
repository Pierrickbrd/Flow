# Working on Flow

How Flow is built, tested and released. The [licence](LICENSE) permits no modification of the
code by others, so pull requests from outside are not accepted; issues are welcome.

Flow is two blocks with two toolchains, coupled by one file:

```
contract/   the API, as an OpenAPI file — the only coupling between the blocks
server/     Rust · cargo             the server
desktop/    C++ / QML · cmake        the application, for Linux
tools/      Python                   the guards, and release tools
packaging/  the desktop entry, and the package lists of Ubuntu
assets/     the logo
```

There is deliberately no attempt to unify the builds: cargo has no reason to know that cmake
exists. They share a repository because a contract change should be one commit, not two.

## Building and testing

```bash
# the server — Rust 1.100 or later
cd server
cargo fmt --check
cargo clippy --all-targets -- -D warnings   # warnings are errors
cargo test --all-targets
# both absolute paths: FLOW_DATA is required, and without FLOW_MEDIA the list is empty
FLOW_DATA=/path/to/data FLOW_MEDIA=/path/to/videos cargo run -- serve

# the application — the packages are listed once, in packaging/ubuntu/client-build.txt
sudo apt-get install $(grep -Ev '^(#|$)' packaging/ubuntu/client-build.txt)
# The package carries its own mpv, newer than the distribution's (Dolby Vision profile 5 needs it).
# A build takes the system's unless told otherwise; to use the pinned one, make it once and name it:
tools/build_mpv.sh "$HOME/.cache/flow-mpv"       # downloads mpv and libplacebo, then builds them
cd desktop
cmake -S . -B build -G Ninja && cmake --build build   # add -DFLOW_MPV_PREFIX="$HOME/.cache/flow-mpv"
ctest --test-dir build --output-on-failure
cmake --build build --target all_qmllint    # it succeeds even with warnings: read them
tests/opens.sh build/flow-desktop           # linking is not opening

# the tools, from the repository root
python3 -m unittest discover -s tools -p 'test_*.py'
python3 tools/conformance.py http://127.0.0.1:8482   # every answer against the contract (needs tools/requirements.txt)
# give it the same FLOW_MEDIA as the server: it then refuses an empty list; /works/{id} is asked when a work is listed, and /works?q=o always
tools/play_report.py <folder of videos>              # what the system's libmpv, not the shipped one, makes of each
```

A build takes the TMDB token it carries from `FLOW_BUILD_TMDB_TOKEN`, and none is needed to build or test: the tests
ask local stand-ins, never the real services. With a real token given, `server/target/` holds it: never share or
cache that folder. One test builds the server again with an invented token, in `server/target/token-probe/`, and
checks that the program does not show it; it takes a couple of minutes the first time.

## Conventions

- **Warnings are errors in every block**: `-D warnings` for Rust, `-Werror` for C++.
- **Tests are named as sentences** — `told_nothing_it_stays_on_the_loopback`.
- **Comments say why**, with the measurement or the incident that made it matter, not what
  the next line does.
- **Every literal in the application is `u"…"_s`** — `bytes_stay_utf8.py` refuses the word
  `Latin1`.
- **Commits follow [Conventional Commits](https://www.conventionalcommits.org/)**:
  `type(scope): subject`, the scope being the block (`server`, `desktop`, `contract`,
  `tools`, `install`, `ci`). The body lists what changed, one line per change, naming where.

## Branches

- `main` is the one branch: work lands there through pull requests, and a release is a tag on
  it.
- Work happens on `feature/…`, `fix/…`, `docs/…` or `chore/…` branches cut from `main`, and
  merged back without fast-forward, so that each branch stays visible in the history.

## Versions and releases

The version is written in one place, the `VERSION` file at the root: CMake reads it for the
application, the server's build refuses to compile when `server/Cargo.toml` says otherwise,
and every package is named after it.

To release `X.Y.Z`:

1. On `release/X.Y.Z`, write `X.Y.Z` in `VERSION`, in `contract/openapi.yaml` and in
   `server/Cargo.toml` (then `cargo update -p flow-server`), and date the `## X.Y.Z` section of `CHANGELOG.md`. Merge
   it into `main` through a pull request.
2. `python3 tools/release_notes.py vX.Y.Z` must print that section.
3. Tag the merge, `git tag -a vX.Y.Z -m "Flow X.Y.Z"`, and push the tag. The `release`
   workflow runs `ci` whole and opens a **draft** release with the Debian packages and static
   server binaries for x86-64 and ARM64, the application's Debian packages (Ubuntu 24.04 and 26.04), `install.sh` and
   `SHA256SUMS`.
4. Read the draft, then publish it: `install.sh` only ever reads the latest published release.

The `release` workflow can also be run by hand: it builds everything and publishes nothing.

The secret `FLOW_TMDB_TOKEN` gives the released server its token. Only the build of the static binaries on a tag
receives it; pull requests, branches and runs by hand build without one, and so does a repository that has no such
secret.

## Analysis

SonarCloud analyses `main` and pull requests, with the coverage the tests wrote down. It takes
the repository variable `SONAR_ENABLED` at `true` and the secret `SONAR_TOKEN`; Dependabot's
pull requests have no access to the secret and are not analysed.
