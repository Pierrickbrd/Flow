# Security policy

## Supported versions

Fixes are made to the latest release only.

## Reporting a vulnerability

Please do not open a public issue. Report it privately from the repository's **Security**
tab, with « Report a vulnerability », and include the version (`flow-server --version`,
`flow-desktop --version`), what an attacker needs, and the steps that show it.

The server has no access control yet: it listens on the loopback only, unless told otherwise
with `FLOW_HOST`. Whoever reaches it reads the videos, can change where each was left and which film or series it is
said to be, and can search TMDB with the server's token. Do not put it on a network you do not trust.

## What the server sends, and its token

With a TMDB token, the titles and years read from file names, and the searches made to correct a match, are sent to
TMDB. The TMDB and IMDb identifiers of the works kept are sent to TheIntroDB and IntroDB. The
[README](README.md#what-leaves-your-computer) has the detail.

The token built into a released server is masked so that it cannot be read in the program. This does not hide it
from someone who reverse-engineers or traces the program, and its extraction is not a vulnerability to report. A
token you write in `FLOW_DATA/tmdb-token` is a secret: keep that file readable by the server's account only, and
treat a backup of the data folder that holds it likewise.
