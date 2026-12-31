# Third-party components

| Component | Covers | Licence, and where its text is |
|---|---|---|
| Rust crates | linked into `flow-server` | each crate's own; `licenses/server-crates/` in the `flow-server` package |
| musl | the C library linked into `flow-server` | MIT; `packaging/licenses/musl.txt` |
| SQLite | built into `flow-server`, from the sources `libsqlite3-sys` carries | public domain |
| Qt 6 | used by `flow-desktop`, from the system's packages, not shipped with Flow | LGPL-3.0; `/usr/share/common-licenses/LGPL-3` |
| mpv (libmpv) | shipped in the `flow-desktop` package, built by `tools/build_mpv.sh` without its GPL parts | LGPL-2.1-or-later, some files ISC or MIT; `licenses/` in the `flow-desktop` package, where `SOURCES` names the exact sources |
| libplacebo, with fast_float and the loader glad generates | linked into that libmpv | LGPL-2.1-or-later, MIT, and others named in the files; `licenses/` in the `flow-desktop` package |
| FFmpeg, libass and the other libraries libmpv uses | from the system's packages, not shipped with Flow | as the distribution builds them; `/usr/share/doc/<package>/copyright` |
