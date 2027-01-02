# Third-party components

| Component | Covers | Licence, and where its text is |
|---|---|---|
| Rust crates | linked into `flow-server` | each crate's own; `licenses/server-crates/` in the `flow-server` package |
| musl | the C library linked into `flow-server` | MIT; `packaging/licenses/musl.txt` |
| SQLite | built into `flow-server`, from the sources `libsqlite3-sys` carries | public domain |
| BoringSSL and other cryptographic code | built into `flow-server`, from the sources `ring` carries | Apache-2.0 and ISC; `licenses/server-crates/ring-*/` in the `flow-server` package |
| Mozilla's list of root certificates | built into `flow-server`, from `webpki-roots` | CDLA-Permissive-2.0; `licenses/server-crates/webpki-roots-*/` in the `flow-server` package |
| Qt 6 | used by `flow-desktop`, from the system's packages, not shipped with Flow | LGPL-3.0; `/usr/share/common-licenses/LGPL-3` |
| mpv (libmpv) | shipped in the `flow-desktop` package, built by `tools/build_mpv.sh` without its GPL parts | LGPL-2.1-or-later, some files ISC or MIT; `licenses/` in the `flow-desktop` package, where `SOURCES` names the exact sources |
| libplacebo, with fast_float and the loader glad generates | linked into that libmpv | LGPL-2.1-or-later, MIT, and others named in the files; `licenses/` in the `flow-desktop` package |
| FFmpeg, libass and the other libraries libmpv uses | from the system's packages, not shipped with Flow | as the distribution builds them; `/usr/share/doc/<package>/copyright` |
| Barlow Condensed | font built into `flow-desktop` | OFL-1.1; `packaging/licenses/OFL-BarlowCondensed.txt`, and `licenses/` in the `flow-desktop` package |
| Inter | font built into `flow-desktop` | OFL-1.1; `packaging/licenses/OFL-Inter.txt`, and `licenses/` in the `flow-desktop` package |
| TMDB's logo | built into `flow-desktop`, unchanged, for the attribution TMDB asks for | a mark of TMDB, used under its [attribution rules](https://www.themoviedb.org/about/logos-attribution) |
| Material Icons Round | icon font built into `flow-desktop` | Apache-2.0; `packaging/licenses/Apache-MaterialIcons.txt`, and `licenses/` in the `flow-desktop` package |
