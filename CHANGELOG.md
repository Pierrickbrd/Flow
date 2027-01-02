# Changelog

Every visible change to Flow, by release. Flow follows [Semantic Versioning](https://semver.org/):
the server, the application and the API share one version.

## 0.1.0 — unreleased

### Added

- A server that answers `/health`, its Debian package and its systemd service.
- With a TMDB token, the server looks up the films and series it recognised and keeps their titles, French
  overviews, cast and images, sorted into films, series and anime; `GET /works`, `/works/{id}` and `/images/{name}`
  give them. A work whole also has its rating, a film's running time, the year a series ended, its creators or
  directors and the French certification, what of it is on the disk, the
  episodes TMDB does not list included, the other files of a film or an episode, where each video was left, and what to
  go on with.
  `GET /works?q=` searches the titles and original titles, without regard to accents or case, and the file and folder
  names of the videos that were not recognised, each given with its folder.
  The list can be asked by category, genre, year or what is not seen yet, and sorted by title, date added or year; it
  says how much of each work is seen, and `GET /works/filters` gives the genres and years there are.
  `GET /home` gives the home page, or that of a category: what to take up again, what was added last, and a few works
  to show large.
  A released server is to carry a token, masked but extractable; a file `tmdb-token` in the data folder
  replaces it. Nothing is kept more than 180 days without being fetched again.
- A wrong match can be put right through the API (`GET /search`, `PUT /videos/{id}/work`), and stays put right.
  Each result has its overview and its poster, which `GET /images/{name}` relays from TMDB without keeping it.
- Titles and years read from file names are sent to TMDB, TMDB and IMDb identifiers to TheIntroDB and IntroDB. The
  README says what goes where.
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
- `flow-desktop` opens on a home page: featured works, what to resume, what comes next and what was added last, for
  the whole library or for the films, the series or the anime alone. A click on a card of the first two rows plays at
  once. The films, the series and the anime each have all their titles under these rows, by genre, year or not seen
  yet, and sorted by title, date added or year. A poster, or "Détails", opens the page of the film or of the series:
  what it is about, who made it and plays in it, what to go on with, and each season's episodes, those that are not on
  the disk in grey. The magnifier finds titles in the library, and plays the files that were recognised as nothing, by
  their name or that of their folder. A wrong title is put right from its page, or from the file found: TMDB is searched
  and the one chosen is kept, for all the files of the same series name when it is one. Arrows and Enter choose, Escape
  comes back. It says when the library is empty or the server cannot be reached, tries again when asked, and names on
  the home page the folders that cannot be read. "À propos", in the header, has the mention of TMDB and the version.
- `flow-desktop <files or folders>` plays them through libmpv: space pauses, the arrows jump ten seconds, F goes full
  screen, N and P change file, A and S change audio and subtitle track, L lists the files, I says what mpv is doing.
- The screen does not turn off while a video plays, on a desktop that answers `org.freedesktop.ScreenSaver`.
- `tools/play_report.py`, which says for each file whether libmpv opens it, jumps in it, and what decodes it.

### Known limits

- Titles and overviews are fetched in French, whatever the language of the system.
- A video whose name is not recognised cannot be matched by hand: rename the file.
- No route takes a corrected video back to automatic matching, and adding `[tmdbid-N]` to its name changes nothing
  unless two files of its title have been there.
- A correction is not checked with TMDB: an identifier it does not know leaves the video without a work.
- Series of one title with no year in their folder are told apart by the seasons and episodes held; when several
  have them all, none is taken. Files numbered otherwise than TMDB can lead to the wrong one, and a season that
  arrives later and settles the doubt is used within a week.
- Titles are compared on their letters and digits only, which can rarely match the wrong work.
- A marker made for another cut of a film is ignored, and the second service is then not asked.
- An image TMDB refuses is not asked for again until the server restarts.
- Without a graphics card (a virtual machine without 3D), a video can stay black while its sound plays.
- Subtitle files placed beside a video are not loaded when it comes from the server.
- Files that exchange or shift their names, as when episodes are numbered again, leave each position with the name.
- A video renamed while it plays loses the position reached since.
- A trailer or extra in the film's folder keeps the position from following a new version.
- The package for Ubuntu 24.04 decodes VA-API with a copy.
