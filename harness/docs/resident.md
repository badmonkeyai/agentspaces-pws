# The resident

Written for: developers who run Claude Code, Codex, Antigravity CLI or Grok Build CLI with the `agentspaces` command, and operators.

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

## Upgrading the resident

Build/install the shared command from the PWS repository root with `cargo install --locked --path harness/rust`. Replacing the executable leaves an existing resident process on its old code. If `session_context` is unknown or native context/Stop/checkpoint routes are missing, inspect `$AGENTSPACES_HOME/resident.json` and the running process.

Stop that specific resident through its service manager, or with Ctrl-C if you launched it in the foreground. For a background process, send SIGTERM to the PID you verified in `resident.json`; avoid broad process-name kills. Then start `agentspaces resident` again or let a client hook/MCP call autostart it. `agentspaces status` confirms the group and registered sessions.

This is the Rust resident, separate from the Java PWS service. A PWS restart alone does not load a new Rust binary. See [native package upgrade order](plugins.md#antigravity-cli) before replacing a binary whose receipt owns an older native package.

### Upgrading while sessions work

Restart one holder at a time, so the group always holds what its sessions are working on:

1. The PWS first. While it restarts, the resident keeps every space on disk and in memory, and its sessions go on
   working. Wait until the PWS answers and the resident has rejoined (`agentspaces status`) before the next step.
2. Then the resident. The PWS keeps the spaces while the resident is down. On a machine with several residents
   (other users' homes), restart them one after another, never two at once.

What carries a session across the resident's restart:

- **The bridge waits.** A model's MCP call made while no resident listens is tried again with a short backoff for
  up to `AGENTSPACES_BRIDGE_WAIT` (30 s) before the bridge answers it with an error. A hook does not wait: it carries
  on without context, and the next hook finds the resident.
- **The session comes back at its first call.** The resident tells each Claude Code, Codex or Grok bridge which
  session it credited the bridge's calls to (the `x-agentspaces-session` header). A restarted resident that has not
  seen the session's hooks yet registers that session from the bridge's headers, under the same agent as before.
  Antigravity's bridge serves every conversation of its process, so the resident never registers a session from it;
  its conversations come back at their next hook.
- **Claims are readopted.** The resident keeps the tasks its sessions hold in `claims.json`. A restarted resident
  certifies each claim's agent again under the same name and finds its take, so the session's next `task_update`
  finds the task still held and can complete or fail it. A take it does not find yet stays remembered until it
  lapses, and the session's own call looks for it again.
- **A readopted claim is not renewed.** The agent's key is new after a restart, and a renewal must be signed by a
  key whose certificate covers the claim's first stamp. So the claim lapses at the expiry it had (at most 15 minutes
  after its last renewal). A `task_update` progress after the restart still writes the progress, answers
  `"renewed": false` and says when the claim lapses: finish the task before then, or claim it again once it lapses.
  Restart the resident when few claims are near their expiry.

A restarted resident does not wait for its copy of the spaces to catch up with the PWS before `reserve` or
`space_create`: the durable copy it restores before it serves holds the reservations and spaces of a short restart.
It checks again once the Rust space library can say when a copy has caught up.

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
- `claims.json`: the tasks and requests its sessions hold (the task, its space, the session's agent, and when the
  claim lapses), owner-only, rewritten at each claim, renewal and finish. A restarted resident readopts them (see
  [Upgrading while sessions work](#upgrading-while-sessions-work)).
- `spaces/<group id>/<space>.state`: the durable copy of the spaces the resident holds (the harness
  spaces, `data`, and the group's created spaces), owner-only. A restarted resident brings them back
  before any session registers, so what its sessions wrote survives a restart even when nobody else is
  online. A restore checks every signature again and leaves out entries whose leases ended meanwhile.
  Written on the resident's 5 s tick when a space changed, and at a clean stop.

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
| `AGENTSPACES_CACHE` | on | `0` turns the data cache (D14) off; a repository turns it off with `"cache": false` in `.agentspaces/live.json` |
| `AGENTSPACES_CACHE_TTL` | `60` | minutes a cached copy lives (1 to 1,440); caching the same content again renews it |
| `AGENTSPACES_CACHE_MAX` | `1048576` | the largest file or derived text cached, in bytes; larger text than 16,384 characters goes to the content swarm |
| `AGENTSPACES_DURABLE` | on | `0` turns the durable copy of the spaces (`spaces/`) off |
| `AGENTSPACES_KEEP_GOING` | on | `0` turns the keep-going `Stop` gate off: a stop that holds no task is not offered open work, and an unfinished claim is not continued |
| `AGENTSPACES_BRIDGE_WAIT` | `30s` | how long the MCP bridge tries a message again while no resident answers (a restart) before it answers an error; at most `10m` |
| `AGENTSPACES_AUTOSTART` | `1` | `0` stops hooks and the MCP bridge from starting a resident (they try at most every 30 s) |
| `AGENTSPACES_CACHE` | enabled | `0` disables resident cache storage independently of live reporting |
| `AGENTSPACES_CACHE_TTL` | `60` | default cache lifetime in minutes |
| `AGENTSPACES_CACHE_MAX` | `1048576` | cache file/text size limit in bytes |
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
| `POST /harness/v1/sessions/{id}/context` | native changed-context delivery; optional `force` refresh |
| `POST /harness/v1/sessions/{id}/stop` | snapshot plus optional native completion reminder (`allowReminder`) |
| `POST /harness/v1/sessions/{id}/checkpoint` | snapshot without inventing assistant text |
| `POST /harness/v1/sessions/{id}/cache` | cache an eligible file as `source` or `edited`; independent cache controls apply |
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
files need no change. Stop the daemon, put the binary on your `PATH` (`cargo install --locked --path harness/rust` from the PWS repo root), and
the next hook starts the resident. Its group differs: the daemon's `daemon.yml` group is not read; the
resident joins your PWS, your fleet file, or its own group, as above.
