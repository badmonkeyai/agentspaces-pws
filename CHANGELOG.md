# agentspaces-pws changelog

What changed in the personal workspace (PWS), newest first.

## Unreleased: 0.8.0

The first public version, from its own repository. It builds on the AgentSpaces 0.8.0 core. Nothing is
on Maven Central yet; build from a clone, as [CONTRIBUTING.md](CONTRIBUTING.md) lays out.

- **The `data` space (2026-12-11).** The PWS holds `data`, where the Groovy console's recipes and
  card-catalog notebooks write, beside `files` and the harness spaces, so what they write is kept while no
  notebook is open.
- **Agents' spaces (2026-12-10).** A `team-*` space a coding session creates opens in the running PWS
  without a restart, and the Spaces page shows its purpose and who created it. Every start tightens the
  permissions of the PWS directory and refuses to start on a readable private key or token.
- **Running at login (2026-11-28).** `service install|uninstall|status [--dry-run] [--java=<path>]`
  writes a launchd agent on macOS or a systemd user unit on Linux, run under umask 077. The process log
  goes to `logs/pws.log`.
- **Join by invite key and join requests (2026-11-28).** The Groups page joins another PWS's invite
  group with its key. Programs without a key ask to join with a request the founder approves after
  matching a verification code; the harness, the Rust `aspace` CLI, and the Groovy console can send one.
- **Your other programs find it (2026-11-26).** The PWS writes `~/.agentspaces/pws.json` while it runs.
  The harness resident, the Groovy console, and AgentSpaces Desktop read it, pin the PWS's peer and home
  group, and join the home group; your own programs join an invite group through an owner-only local
  invite. The Sessions page shows this machine's coding sessions, their live work, and their notes.
- **Network exposure, invites, and approval (2026-11-26).** The Access page opens the PWS to one network
  address, limited to allowed address ranges, with the peer on TLS port 7672. `invite` groups admit by
  `aspace-inv1` invite keys, each with its own secret and expiry, and by approved join requests;
  revoking a key or an approval evicts the peers it admitted.
- **Actions (2026-11-26).** Found, join, and leave groups, and share and fetch files through the
  file-share convention Desktop and the Groovy console use. A change restarts the Spring context in
  place, keeps the browser's session, and undoes itself when the new configuration does not start.
- **The web UI (2026-11-25).** Home, Groups, Spaces, Sessions, Files, Peers, Access, and Log pages on
  `127.0.0.1:7670`, signed in with a one-time link (`open`) or the install token, redrawn by Server-Sent
  Events, in the AgentSpaces brand with light and dark schemes, checked against WCAG 2.1 A and AA. A
  daily log of what changed, kept 30 days. The core console beside it on 7673.
- **The PWS (2026-11-25).** A Spring Boot application on the AgentSpaces starter that founds a signed
  home group on first start, serves the beacon document at `/.well-known/agentspaces/beacon.json`, and
  holds its keys, foundings, and settings in an owner-only directory, `~/.agentspaces/pws`. Ports 7670
  to 7673.
