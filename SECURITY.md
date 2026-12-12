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

## Scope

In scope: anything in this repository that lets a caller without the token use the API or the web UI,
that reaches them from off the machine, that admits a peer to an `invite` group without a valid key,
approval, or local invite, that lets a revoked key or approval keep its access, that renders peer text
as HTML, that writes a key, token, or credential readable by others, or that lets a forged beacon or
founding pass a client's checks.

Out of scope: the clients that join the PWS (report those in their own repositories), and an `open`
group whose operator exposed it as above.

## Supported versions

During 0.x, only the latest minor release receives security fixes.
