# Changelog

Every visible change to Flow, by release. Flow follows [Semantic Versioning](https://semver.org/):
the server, the application and the API share one version.

## 0.1.0 — unreleased

### Added

- A server that answers `/health`, its Debian package and its systemd service.
- The server lists the videos of one folder and sends them, whole or in part. `install.sh server --media <folder>`
  names it; in a home folder, the service is shown that folder and nothing else there.
- The server closes a connection that says nothing for ten seconds, and serves 256 at once: the others wait.
- When the disk does not answer, the server says so instead of waiting for ever: after thirty seconds for the list. A
  video has thirty seconds to be found and thirty more to be opened.
- `install.sh` refuses a port below 1024 and most addresses the server cannot read, before it builds or installs anything.
- An application that opens, and its Debian package.
- `flow-desktop <files or folders>` plays them through libmpv: space pauses, the arrows jump ten seconds, F goes full
  screen, N and P change file, A and S change audio and subtitle track, L lists the files, I says what mpv is doing.
- `tools/play_report.py`, which says for each file whether libmpv opens it, jumps in it, and what decodes it.
