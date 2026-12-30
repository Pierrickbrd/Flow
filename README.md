# Flow

A video server and its application for films, series and anime kept on your own disks.

Flow is at its very beginning: the server only says that it is up, and the application plays
the files it is given, with no library yet. Nothing is released yet.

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
