# Changelog

Every visible change to Flow, by release. Flow follows [Semantic Versioning](https://semver.org/):
the server, the application and the API share one version.

## 0.1.0 — unreleased

### Added

- A server that answers `/health`, its Debian package and its systemd service.
- The server lists the videos of one folder and sends them, whole or in part. `install.sh server --media <folder>`
  names it; in a home folder, the service is shown that folder and nothing else there.
- The server keeps where each video was left, and gives it back with the list. Under 30 seconds nothing is written;
  from the start of its end credits, which TheIntroDB or IntroDB give, or else past nine tenths, a video is seen.
- The position follows a video that is renamed, moved, or replaced by another file of the same film or episode, when
  only one file can be it. A folder that held videos and is now empty, as an unmounted disk is, is listed with those
  that cannot be read, and nothing in it is forgotten. Removing an empty folder that is not wanted clears it.
- The server says what each video was recognised as from its file and folder names: a film with its year, or an
  episode with its series, season and number. The application lists and plays it under that name, sorted by series or
  film title, then season and episode; a name it cannot read is left as the file is called.
- The application takes a video up five seconds before where it was left, and the list says how long is left.
- The server closes a connection that says nothing for ten seconds, and serves 256 at once: the others wait.
- When the disk does not answer, the server says so instead of waiting for ever: after thirty seconds for the list. A
  video has thirty seconds to be found and thirty more to be opened.
- `install.sh` refuses a port below 1024 and an address the server cannot read, before it builds or installs anything.
- An application that opens, and its Debian packages for Ubuntu 24.04 and 26.04. It carries its own mpv, newer than the distribution's.
- `flow-desktop` shows the server's videos, a plain list for now, and plays the one chosen. Arrows and Enter choose,
  Escape comes back. It says when the server cannot be reached, and which folders it could not read.
- `flow-desktop <files or folders>` plays them through libmpv: space pauses, the arrows jump ten seconds, F goes full
  screen, N and P change file, A and S change audio and subtitle track, L lists the files, I says what mpv is doing.
- The screen does not turn off while a video plays, on a desktop that answers `org.freedesktop.ScreenSaver`.
- `tools/play_report.py`, which says for each file whether libmpv opens it, jumps in it, and what decodes it.

### Known limits

- Without a graphics card (a virtual machine without 3D), a video can stay black while its sound plays.
- Subtitle files placed beside a video are not loaded when it comes from the server.
- Files that exchange or shift their names, as when episodes are numbered again, leave each position with the name.
- A video renamed while it plays loses the position reached since.
- A trailer or extra in the film's folder keeps the position from following a new version.
- The package for Ubuntu 24.04 decodes VA-API with a copy.
