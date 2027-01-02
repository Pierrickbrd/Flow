# Flow

A video server and its application for films, series and anime kept on your own disks.

Flow is at its very beginning: the server lists the videos of one folder, sends them and gathers what is
known of each film and series, and the application shows them by title and plays the one chosen, or the files it is
given. Nothing is released yet.

The application's packages are made for Ubuntu 24.04 and 26.04.

The application asks the server on this computer, `http://127.0.0.1:8482`; `FLOW_SERVER` names
another address.

It opens on what to resume and what was added last, then has the films, the series and the anime each on their page.
A file that was recognised as nothing is found by the search, by its name or that of its folder. The folders that could
not be read, or that are now empty, are named at the bottom of the home page.

The server is told its folder at installation, `./install.sh server --media /path/to/videos`;
an update keeps it. Its account, `flow`, must be able to read the folder.

The server keeps the videos it has seen, and where each was left, in `/var/lib/flow`; started by hand, it takes that
folder from `FLOW_DATA`. The application shows what is left of a started video and takes it up
five seconds before. Removing or purging `flow-server` keeps `/var/lib/flow`, and the positions with it: deleting
that folder by hand forgets them.

## Information about the films and series

With a token of [TMDB](https://www.themoviedb.org), the server looks up each film and series it recognised and keeps
its titles, French overviews, cast and images, sorted into films, series and anime. The application shows them, and
puts a wrong match right, as the API does (`GET /search`, then `PUT /videos/{id}/work`). Nothing of TMDB is kept
more than 180 days without being fetched again, which is done from 150 days on. Without a token or without the
internet, videos are listed and played as before, those that were never looked up being found by the search.

### What leaves your computer

| To | What | When |
|---|---|---|
| `api.themoviedb.org` | the title and year read from file and folder names, the TMDB identifiers found there (`[tmdbid-N]`), what is searched for to correct a match, and the token | with a token |
| `image.tmdb.org` | the names of the images to download, and those of the posters shown among search results | with a token |
| `api.theintrodb.org` | the TMDB identifier of each film or episode kept, with its season and episode numbers | for the works kept |
| `api.introdb.app` | its IMDb identifier, with its season and episode numbers | when TheIntroDB does not know |

The last two say where the end credits start; they take no account and are never given the token. As with any
request, each service sees your IP address. No path or file is ever sent. No setting turns these requests off; a
server that never had a token keeps no work, and so sends nothing.

### The token

Released builds of the server are to carry a token of Flow's. It is masked in the program, so that it cannot be read
there, but **it can be extracted** by whoever takes the program apart or watches it run: no distributed program can
prevent that. A build you make yourself carries none.

To use your own, write your TMDB « API Read Access Token » alone in the file `tmdb-token` of the data folder
(`$FLOW_DATA/tmdb-token`, `/var/lib/flow/tmdb-token` once installed), readable by the account that runs the server
and nobody else, then restart it. It is used in place of the built-in one:

```bash
sudo install -o flow -g flow -m 600 my-token /var/lib/flow/tmdb-token
sudo systemctl restart flow-server
```

### Backing up

Copy `flow.db` **together with `flow.db-wal`**, when there is one, from the data folder, preferably with the server
stopped: the latest positions and corrections can be in the second file only. The `images/` folder can be downloaded
again.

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
