# Flow

A video server and its application for films, series and anime kept on your own disks.

Flow is at its very beginning: the server lists the videos of one folder and sends them, and the
application shows that list and plays the one chosen, or the files it is given. Nothing is released yet.

The application's packages are made for Ubuntu 24.04 and 26.04.

The application asks the server on this computer, `http://127.0.0.1:8482`; `FLOW_SERVER` names
another address.

Its list names each video by what its file and folders say: "Series · S1 E2 · Title" for an episode, "Title (year)"
for a film, and the file name when they say neither. It is sorted by series or film title, then season and episode.

The server is told its folder at installation, `./install.sh server --media /path/to/videos`;
an update keeps it. Its account, `flow`, must be able to read the folder.

The server keeps the videos it has seen, and where each was left, in `/var/lib/flow`; started by hand, it takes that
folder from `FLOW_DATA`. The application shows what is left of a started video and takes it up
five seconds before. Removing or purging `flow-server` keeps `/var/lib/flow`, and the positions with it: deleting
that folder by hand forgets them.

```
contract/   the API, as an OpenAPI file, the only coupling between the two
server/     Rust               the server
desktop/    C++ / QML (Qt 6)   the application, for Linux
tools/      Python and shell   the guards that keep them in step, and release tools
```

[CONTRIBUTING.md](CONTRIBUTING.md) says how it is built, tested and released.

## Licence

Free to install and to use; the source is published for reading, not for reuse. See
[LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
