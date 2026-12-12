# The resident

Written for: developers who run Claude Code or Codex with the `agentspaces` command, and operators.

The resident is the `agentspaces` binary running as `agentspaces resident`: one fleet member per developer, holding a fleet agent for each coding session. Hooks and the MCP
bridge reach it over a Unix socket. It needs no Java and no Node.

## Starting it

You rarely start it yourself. A hook that finds no resident starts one in the background and carries
on without waiting. That hook adds no context; the next hook finds the resident. To run one in the
foreground:

```sh
agentspaces resident            # Ctrl-C retires its sessions and stops it
agentspaces status              # resident unix:/Users/you/.agentspaces/resident.sock ...
```

Only one resident runs per home. A second exits at once.

## Which group it joins

The resident picks the first of these that applies:

1. **Your personal workspace (PWS).** The resident looks for `AGENTSPACES_PWS` (a URL, or `off`),
   then `~/.agentspaces/pws.json` with a live process. It then:
   - fetches the PWS's signed beacon document;
   - checks the home group's founding;
   - joins the home group through the bootstrap chain.

   It trusts `pws.json` only when you own it and no one else can write it. That file names the PWS's
   PeerID, which must sign the beacon, and the home group's id. Over plain HTTP the resident talks only
   to loopback, unless you name the PWS's PeerID in `AGENTSPACES_PWS_PEER`.
2. **Your fleet configuration.** That is `~/.config/agentspaces/fleet.yaml`, `ASPACE_CONFIG`, or the
   `ASPACE_SEEDS`, `ASPACE_GROUP`, `ASPACE_JOIN`, or `ASPACE_BEACON` variables.
3. **A group of its own.** It founds the text `agentspaces-harness/<user>` and listens on
   `127.0.0.1:7471`. The context package calls this group `harness`.

Without a PWS, the resident looks for one every minute. When one appears, it moves to the PWS's home
group and keeps its sessions; notes it wrote before stay in the old group.

### Joining someone else's invite group

To join a group another person's PWS founded with invite admission, ask that PWS:

```sh
agentspaces join-request http://192.168.1.20:7670 --group aspace://<group id>
```

The command prints a verification code. The PWS's owner sees the same code beside your request and
approves it only when the two match. The command waits for them (10 minutes, `--wait <seconds>`), then
keeps the credential in the resident's keystore. Point the resident at that PWS and group
(`AGENTSPACES_PWS=http://192.168.1.20:7670`, `AGENTSPACES_PWS_GROUP=<group name>`, and
`AGENTSPACES_PWS_PEER=<its PeerID>` because the address is not loopback), and it presents the
credential when it joins.

## Files

All of these live in its home, `$AGENTSPACES_HOME` (default `~/.agentspaces`):

- `resident.sock`: the harness API, mode 0600. The resident accepts only connections from your user,
  and calls carry no token. A home whose path is too long for a Unix socket uses
  `/tmp/agentspaces-<uid>/<hash>.sock`, in a directory only you can use.
- `resident.json`: the pid, the socket, the loopback URL, the peer, the group, and how it joined. It is
  removed at a clean stop.
- `logs/resident.log`: the resident's log, rolled at 10 MB with three older files kept. A resident you
  run yourself writes it to stderr too. `logs/resident.out` holds what a resident a hook started printed
  before its log began, rewritten at each start.
- `token`: the install token, owner-only. The loopback API needs it.
- `keys/`: the peer's key pair. `ASPACE_KEYSTORE` overrides it. `keys/credentials/<group id>` holds a
  join credential `agentspaces join-request` was given; the resident presents it when it joins that
  group.
- `live.json`: the live switch, after `agentspaces live on` or `off`.

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `AGENTSPACES_HOME` | `~/.agentspaces` | the home |
| `AGENTSPACES_PWS` | the address file | a PWS URL, or `off` |
| `AGENTSPACES_PWS_GROUP` | `home` | the PWS group to join |
| `AGENTSPACES_PWS_PEER` | from `pws.json` | the PeerID that must sign the beacon of a PWS `AGENTSPACES_PWS` names |
| `AGENTSPACES_PWS_JOIN_WAIT` | `20s` | how long a starting resident keeps trying its PWS (waits of 1, 2, 4, then 8 s) before it goes on in a group of its own; also while a PWS installed here (its directory exists) restarts and has not yet rewritten `pws.json`; `0s` tries once |
| `AGENTSPACES_PWS_RECHECK` | `60s` | how often a resident without a PWS looks for one |
| `AGENTSPACES_RESIDENT_PORT` | `7470` | the loopback API with the token, or `off` for the socket only; a port someone else holds leaves the socket only |
| `AGENTSPACES_RESIDENT_LISTEN` | `tcp://127.0.0.1:7471` | the peer listener of a group of its own |
| `AGENTSPACES_LIVE_DEFAULT` | `off` | the live switch before anyone sets it |
| `AGENTSPACES_REDACT` | none | extra redaction patterns, one per line |
| `AGENTSPACES_AUTOSTART` | `1` | `0` stops hooks and the MCP bridge from starting a resident (they try at most every 30 s) |
| `AGENTSPACES_LOG` | `info` | the log filter, `RUST_LOG` syntax |

The other settings are fixed at these defaults:

| Setting | Default |
|---|---|
| session lifetime | 24 hours |
| card lifetime | 15 minutes |
| card refresh | 5 minutes |
| presence lease | 5 minutes |
| context package | 4,000 characters |
| context notes | 5 |
| context tasks | 5 |
| note lifetime | 30 days, at most 365 days |
| search results | 50 at most |
| repeated-write memory (`dedup-window`) | 10 minutes |
| live entries | 24 hours |
| edit notes | 30 minutes after the last edit |

## The API

JSON over HTTP. On the socket a call needs nothing more; on loopback every call carries
`Authorization: Bearer <token>`, a request whose `Host` is not loopback is refused, and so is a body over
64 KiB on either. The command uses the socket when it exists. Set `AGENTSPACES_URL` (with
`AGENTSPACES_TOKEN`, or the token file) to call a resident over loopback instead.

| Route | What it does |
|---|---|
| `POST /harness/v1/sessions` | registers a session, or heartbeats a known one; with `"context": true` the answer carries the context package |
| `GET /harness/v1/sessions` | the registered sessions |
| `POST /harness/v1/sessions/{id}/heartbeat` | keeps a session and its presence alive |
| `DELETE /harness/v1/sessions/{id}` | retires a session now |
| `GET /harness/v1/context?session=&cwd=&repo=` | the context package |
| `GET /harness/v1/status` | the peer, the group, the member count, and the sessions |
| `POST /harness/v1/notes` | writes a note as `session`'s agent, or as `harness` (with `project`) finds; `operationId` makes it idempotent |
| `GET /harness/v1/notes?q=&tags=&repo=&limit=` | notes ranked by meaning, with provenance |
| `GET /harness/v1/notes/{id}` | one note |
| `GET /harness/v1/peers?capability=&q=` | the group's agents |
| `POST /harness/v1/sessions/{id}/activity` | a hook's report: heartbeats the session and shares a prompt, turn, plan, plan step, or edit note; answers with overlaps and the digest |
| `GET/POST /harness/v1/live` | the live switch: `{"enabled": true}` |
| `GET /harness/v1/live/sessions?repo=` | what each session is doing now |
| `GET /harness/v1/live/activity?session=&repo=&kind=&limit=` | recent activity, newest first |
| `POST /mcp` | the MCP server: one JSON-RPC message per request, stateless, no stream |

## Moving from the Java daemon

The Java daemon (`agentspaces-daemon`) left this repository on 2026-11-26. The resident serves the same
API and the same MCP tools, reads the same home, and writes the same records, so the plugins and hook
files need no change. Stop the daemon, put the binary on your `PATH` (`cargo install --path rust`), and
the next hook starts the resident. Its group differs: the daemon's `daemon.yml` group is not read; the
resident joins your PWS, your fleet file, or its own group, as above.
