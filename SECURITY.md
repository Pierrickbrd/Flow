# Security policy

## Supported versions

Fixes are made to the latest release only.

## Reporting a vulnerability

Please do not open a public issue. Report it privately from the repository's **Security**
tab, with « Report a vulnerability », and include the version (`flow-server --version`,
`flow-desktop --version`), what an attacker needs, and the steps that show it.

The server has no access control yet: it listens on the loopback only, unless told otherwise
with `FLOW_HOST`. Whoever reaches it reads the videos and can change where each was left. Do not
put it on a network you do not trust.
