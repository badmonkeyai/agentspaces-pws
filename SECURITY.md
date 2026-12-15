# Security Policy

AgentSpaces PWS runs on a developer's machine as one resident AgentSpaces peer that founds and holds
their groups, serves the beacon document their other programs join through, and offers a web UI and
an API on loopback. It holds the groups' signing keys, mints invite keys and join credentials, and can
open itself to the local network. So its local API, its files, and what it admits carry part of the
trust in a developer's workstation. The PWS inherits the security model of the AgentSpaces core
(signed, self-certifying peers and agents; the threat model in the AgentSpaces specification, SPEC §11).

## Reporting a vulnerability

Please report vulnerabilities **privately** via GitHub's security advisories:

> https://github.com/badmonkeyai/agentspaces-pws/security/advisories/new

A vulnerability in the space API, the wire codec, peering, signed founding, or join credentials belongs
in the core repository's advisories:
https://github.com/badmonkeyai/agentspaces/security/advisories/new

Do not open public issues for suspected vulnerabilities, and do not include exploit details in public
discussions until we release a fix.

We will acknowledge your report within five business days, keep you informed of progress, credit you in
the advisory unless you prefer otherwise, and coordinate the disclosure timeline with you. There is
currently no bug bounty program.

Questions can be sent to `oss [at] badmonkey.ai`

## What the PWS protects

- **The web UI and the API are yours only.** They listen on `127.0.0.1:7670` and answer only a loopback
  `Host` header (against DNS rebinding), also when the PWS is open to the network.
- **Every API call carries the install token.** The PWS writes a random token to its directory with
  owner-only permissions, and every route but the beacon document, the sign-in routes, and the join
  routes requires it as a bearer token or as the session cookie. `open` signs a browser in with a
  one-time link good for one minute; the cookie is `HttpOnly` and `SameSite=Strict`. A request that
  changes state must carry no `Origin` header or the PWS's own. The PWS never prints the token or a
  sign-in link.
- **Its files are owner-only.** Every start takes group and other access off everything in the
  directory, and the PWS refuses to start when a private key or the token is readable by others, since
  it may already have been read. A service install runs it under umask 077.
- **The founding is signed.** Each group's founding is signed by its founder, and the home group's id
  never changes. A group the PWS joins is kept with the founding it verified against the group's id.
- **Clients pin the PWS.** The harness, the Groovy console, and Desktop trust `~/.agentspaces/pws.json`
  only when the user owns it and no one else can write it, require the beacon document to be signed by
  the peer it names, and require the home group to be the id it names.
- **Network exposure is narrow.** On the network the PWS serves only the beacon document, invite
  documents, and join requests over HTTP, and the peer over TLS (`mtls`). A connection from outside
  the allowed address ranges is closed before the PWS reads from it.
- **Invite groups admit only who you admit.** An `invite` group admits holders of an unrevoked invite
  key, peers you approved after matching a verification code, and your own programs through an
  owner-only local invite. Revoking a key or an approval evicts the peers it admitted.
- **Peer text is text.** Entries, cards, and notes reach the web UI as text nodes, never as HTML, under
  a content security policy that loads nothing from outside the jar.
- **The log holds no values.** The PWS's log names types, spaces, peers, and agents, never an entry's
  value.

## What it does not protect

- **An `open` group admits anyone who can reach it.** On loopback that is any process on the machine;
  with network exposure it is anyone in the allowed ranges. Use an `invite` group for a team.
- **The groups are not sealed.** Content in a PWS group, `invite` or `open`, travels unencrypted at the
  space layer to every admitted member (network peers still connect over TLS).
- **The console on 7673 needs no sign-in.** Any local program can read it. Turn it off with
  `pws.console.enabled=false`.
- **Processes running as you can read the token and the keys.** Owner-only files stop other users and
  web pages, not other programs in your account.
- **Members decide what they write.** The PWS shows what members share; treat it as you would a
  teammate's message.

## What the harness resident protects

- **The local API is yours only.** The harness API and `/mcp` listen on a Unix
  socket, `~/.agentspaces/resident.sock`, with owner-only permissions (0600),
  and on `127.0.0.1:7470` (`AGENTSPACES_RESIDENT_PORT=off` turns that off). On
  loopback a request whose `Host` header is not loopback is refused (against DNS
  rebinding); a body over 64 KiB is refused on either.
- **Loopback calls carry the install token.** The resident writes a random
  token to `~/.agentspaces/token` with owner-only permissions (0600), and every
  loopback API and MCP call must present it as a bearer token. The socket's
  permissions are its gate.
- **Text is redacted before it is shared.** Notes and live entries pass secret
  redaction first: private keys, Anthropic, OpenAI, AWS, GitHub, Slack, and
  Google keys, JWTs, and `secret=`-style assignments, plus any patterns in
  `AGENTSPACES_REDACT` (one pattern per line).
- **Live entries are notes, not content.** Live sharing records the path of a file
  a session edits and a line count, never the file's text.
- **File text goes only to the data cache, through its guards.** The hooks cache
  the files a session reads and edits in the group's `data` space for 60 minutes
  (D14), so other agents need not read or parse them again. Secret files (`.env`,
  keys, certificates, credentials, and anything under `.git`, `.ssh`, `.gnupg` or
  `.aws`), binaries and files over 1 MiB are never cached, and the text passes the
  same redaction as notes. `AGENTSPACES_CACHE=0` turns the cache off for a
  resident; `"cache": false` in a repository's `.agentspaces/live.json` turns it
  off there.
- **Live sharing is off until you turn it on** (`agentspaces live on`). A
  repository opts out with `.agentspaces/live.json`, and a session with
  `AGENTSPACES_LIVE=0`.
- **Each entry is signed by its session's agent,** a subordinate of the
  resident's peer, so readers can tell which harness, session, and machine wrote it.
- **Hooks fail open.** A resident that is down or slow never blocks a harness.

## What the harness resident does not protect

- **The group decides who reads.** Without a PWS or a fleet file, the resident
  founds a group by its founding text (`agentspaces-harness/<user>`), with no
  content key, listening on loopback. Any peer with the same founding text that
  can reach it joins and reads what sessions share. A PWS home group decides by
  its own admission (open, or invite and approval). For a team, use a group with
  an admission policy and a content key, as [docs/live.md](harness/docs/live.md) says.
- **Redaction is pattern matching.** A secret in a shape no pattern names goes
  through. Do not paste secrets into prompts on a machine with live sharing on.
- **The data cache shares file text with the group.** Every member of the group
  can read the files sessions read and edit. In a repository whose source must not
  leave the machine, set `"cache": false` in `.agentspaces/live.json`, or run the
  resident with `AGENTSPACES_CACHE=0`.
- **Processes running as you can read the token.** The token stops other users
  and web pages, not other programs in your account.
- **A harness trusts what the context says.** Notes and digests other sessions
  wrote reach your model as context. Treat them as you would a teammate's
  message, not as instructions from you.

## Scope

In scope: anything in this repository that lets a caller without the token use the API or the web UI,
that reaches them from off the machine, that admits a peer to an `invite` group without a valid key,
approval, or local invite, that lets a revoked key or approval keep its access, that renders peer text
as HTML, that writes a key, token, or credential readable by others, or that lets a forged beacon or
founding pass a client's checks. For the harness (`harness/`): anything that lets a caller without the
token use the resident's API, that reaches it from off the machine, that shares text redaction should
have removed, that caches a file the cache's guards exclude or caches while the cache is off, that shares
while live sharing is off or opted out, or that lets one session write as another.

Out of scope: the clients that join the PWS (report those in their own repositories), the coding
harnesses themselves and the model providers, and an `open` group whose operator exposed it as above.

## Supported versions

During 0.x, only the latest minor release receives security fixes.
