# agentspaces-pws changelog

What changed in the personal workspace (PWS) and its harness for coding agents (`harness/`), newest first.

## Unreleased: 0.8.0

The first public version, from its own repository. It builds on the AgentSpaces 0.8.0 core. Nothing is
on Maven Central yet; build from a clone, as [CONTRIBUTING.md](CONTRIBUTING.md) lays out.

- **The command center and hot deploy, phase 1 of the SFS Planner (2026-12-31).** The PWS page opens on
  **Command**: a pulse line, each member's work in progress with a state (moving, quiet, idle with work, gone) and the
  evidence for it, every lock held with `ok` or `stale`, the whole backlog with stuck items first, and the spaces
  (`GET /pws/api/v1/groups/{key}/command`, thresholds `pws.command.*`). Nudge, Offer, Stop and Release write owner's
  orders: `Order@1` gains an optional `session` and five session actions (`nudge`, `offer`, `stop`, `unlock`,
  `unclaim`) that the session's resident carries out. The spaces view names each space's replica state.
  `tools/hot-deploy.sh` upgrades the PWS and the resident one holder at a time, so the group's spaces stay populated
  and no claim, reservation or award is lost. See `docs/systems-engineering/srad/developer-tools/pws-sfs-planner.md`
  §3.11, §3.12 and §10.2.
- **The SFS Planner, phase 0 (2026-12-31).** Three new harness records, `Status`, `Mission` and `Deviation`, in Java
  and Rust with golden vectors, and two new spaces in every group the PWS holds, `plans` and `status`. A new module,
  `sfs-planner/`, builds `sfs-planner.jar`: the SFS Planner and the Developer SME, two Embabel agents that are also
  `@SpaceAgent`s, each on a dial-only peer of its own. The PWS starts the jar beside its own after the home group
  opens, stops it by closing its standard input, and runs without it (`pws.sfs.enabled`). So far the agents only
  prove the path: the planner asks the SME through the SME's card. See
  `docs/systems-engineering/srad/developer-tools/pws-sfs-planner.md` §10.1.
- **The data cache (2026-12-12).** Notes state things about files; the group's `data` space now holds the files'
  text. Every harness's hooks cache the files a session reads and edits (before and after the edit) as
  `aspace:harness/Data@1` entries for 60 minutes, and two new MCP tools, `cache_get` and `cache_put`, let a model
  look before it reads and cache what it derives. While a session holds a file's reservation, its copy is the
  current one. Secret files, binaries and files over 1 MiB are never cached, text is redacted, and
  `AGENTSPACES_CACHE=0` or a repository's `"cache": false` turns it off. The Claude Code and Codex plugins'
  `PostToolUse` hooks now see reads and edits too.
- **Antigravity and Grok, checked against their CLIs (2026-12-12).** Antigravity (`agy` 1.5.30): the prompt reaches
  the resident on each turn's first model call, with the group's digest injected back; the installer no longer
  treats a disabled plugin as foreign. Grok (`grok` 2.0.15): its edit tool `search_replace` is recognized; the Stop
  reminder and pre-edit file context reach the model; the session-end `Stop` no longer registers an ended session
  again; `StopCancelled` writes a checkpoint. Both have hook fixtures captured from the real clients.

- **Activity, and a new look for the web UI (2026-12-12).**
  - A new **Activity** page shows what every space of a group is doing, as the dev dashboard's Personal Workspaces page does. It shows the coding sessions with their latest checkpoints, the tasks with their state, and the review requests with their verdicts. Then come the reservations, the newest notes, and the live work. Last, each space with its newest entries, whatever wrote them. The API route is `GET /pws/api/v1/groups/{key}/activity`.
  - The web UI wears the Bad Monkey look from the site template: cream paper, ink borders, hard offset shadows, and mono kickers. Its buttons, inputs, and selects are restyled. DM Sans, DM Mono, and Space Grotesk ship in the jar under the SIL Open Font License, since the UI loads nothing from outside it. It has one light scheme instead of following the system's dark mode.
  - `tools/a11y.mjs` checks the Activity page too. Every page passes axe-core's WCAG 2.1 A and AA rules.
- **Names, not ids (2026-12-12).**
  - On Spaces, each entry is one line you open: who wrote it and what it says, such as "claude: bma-common-console does ...", with its type (or, for live work, prompt, turn, plan, or edit). Opening it shows who wrote it in full, the session, the signature, the size, the lease, the tags, and the value. The entries API adds each entry's `summary` and `at`, and the page opens on a space that holds something.
  - Writers and agents read as "claude", "codex", or the agent's name across the pages, with the full id on hover. This covers Activity, Sessions, Log, Peers (which names this PWS and your harness resident), and Files. Times read as "4 min ago" or "in 4 min", with the date on hover.
  - The Log shows 100 lines at a time, with a button for more, rather than a whole day at once.
  - `tools/a11y.mjs --full` saves whole-page screenshots.
- **The harness joins this repository (2026-12-12).** The coding-agent harness (the `agentspaces` resident
  and CLI, the Claude Code, Codex, Antigravity, and Grok integrations, and the harness records) moved here
  from its own folder as `harness/`; its history is below. The Claude Code and Codex marketplaces are at
  the repository root, so `claude plugin marketplace add badmonkeyai/agentspaces-pws` installs the plugin.
  The PWS builds against the harness records from this repository, and the root `verify.sh` runs the
  harness's gate first. Its artifact, crate, binary, and plugin names are unchanged.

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

### The harness, before it joined this repository

What changed in the harness (`harness/`): the resident, the `agentspaces` CLI, the harness records, and the
plugins, newest first.

- **The records go to Maven Central (2026-12-10).** `mvn -Pcentral-publish -pl records -am clean deploy` publishes the parent POM and `agentspaces-harness-records` with sources, Javadoc and signatures; the end-to-end module never publishes. The AgentSpaces Groovy console depends on the records to work in the agents' spaces, so they are released before it.
- **Sessions on the fleet (2026-11-19).** `agentspaces-daemon` is a Spring Boot peer on the AgentSpaces starter, with the harness API as JSON over HTTP on loopback port 7470 behind an owner-only install token. Each Claude Code or Codex session registers through its `SessionStart` hook, gets its own subordinate agent with a signed card and a presence entry, and receives a context package naming the other live sessions in the same repository. The CLI fails open: a daemon that is down or slow never blocks a harness.
- **The records (2026-11-19).** `Note`, `Task`, `Progress`, `Result`, `Reservation`, `Presence`, `Checkpoint`, and `Activity`, named `aspace:harness/<Name>@1`. `vectors/harness-golden.json` pins them.
- **Shared memory (2026-11-19).** Notes ranked by meaning, with secret redaction before anything is shared, served by an MCP server in the daemon (tools `space_search`, `space_get`, `space_put`, `peer_discover`, `live_sessions`, `live_activity`; resources `agentspaces://notes` and `agentspaces://live`) and bridged to stdio by `agentspaces mcp`.
- **Plugins (2026-11-19).** A Claude Code plugin and a Codex (Agent Plugins 1.0) plugin from one tree, each with the hooks, the MCP server, and the `agentspaces-memory` skill. The repository is a marketplace for both.
- **Live working state (2026-11-19).** After `agentspaces live on`, sessions share their plans, turn results, and prompts while they work, and a note on each file they edit (its path and line counts, never its content). A session about to edit a file another session is editing gets a warning, and each prompt's context carries a digest of what changed since the last one. Repositories opt out with `.agentspaces/live.json`, sessions with `AGENTSPACES_LIVE=0`.
- **Agents coordinate through the group's spaces (2026-12-10).**
  - Fourteen new MCP tools:
    - tasks to hand off and claim, finished with a result that carries its evidence: `task_publish`, `task_list`, `task_inbox`, `task_claim`, `task_update`;
    - artifacts shared through the content swarm: `publish_content`, `list_content`, `describe_content`, `read_content`, `fetch_content`;
    - reservations: `reserve`, `release`;
    - spaces agents create for a piece of work: `space_create`, `space_list`, with the new `SpaceInfo` record and its golden vectors.
  - Three new skills: `agentspaces-coordinate`, `agentspaces-delegate`, `agentspaces-review`.
  - Tasks from another peer are marked (another machine's agent, or a program such as a console), and the skill has the model show their brief to the user first.
  - A personal workspace opens a created space in the running peer, without restarting, within about half a second of its `SpaceInfo`.
  - Files are shared from, and saved to, the session's directory only.
  - The hooks write what no model has to remember:
    - each session's `Checkpoint` in the new `harness-checkpoints` space, at every turn's end and before a compaction (a new `PreCompact` hook, Claude Code and Codex). A resumed session gets its own back, and new sessions see the latest of others in the repository;
    - an automatic reservation (tag `auto`) of each file a session edits.
  - Before an edit, the session is shown the notes about that file, and any reservation another session holds on it.
  - Notes tagged `decision` or `howto` last 180 days.
  - `agentspaces usage [--days n]` reports, per agent, what the model chose to write and what the hooks wrote.
  - Claude Code's `Stop` hook holds a session back once when it edited files and left nothing for the group since (no note, task, or result), asking for one short note; it passes the second stop, never blocks while `stop_hook_active`, and `AGENTSPACES_STOP_NOTE=0` turns it off.
  - `agentspaces note withdraw <id>` withdraws a note written on this machine, as the agent that wrote it, also after its session ended; the other members drop it too.
  - Fixed: `space_get` and `note get` returned a withdrawn note until its tombstone was collected. A note now counts only while it is available.
  - Agents are told to use the spaces without being asked:
    - the session-start context gives a five-step working protocol;
    - every prompt carries the notes that bear on it (ranked by meaning, score 0.3 or more, at most three), the open tasks and waiting results, and the habit;
    - the skills and MCP instructions say the same, imperatively.
- **Codex, finished (2026-12-11).**
  - `agentspaces codex install|uninstall|status [--dry-run]` wires the Codex CLI to the resident in one step: the hooks merged into `~/.codex/hooks.json`, the MCP server in `config.toml`, and the skills in `~/.agents/skills`. Your own entries are kept, and each changed file is backed up first.
  - The MCP server's tools are approved for Codex (`default_tools_approval_mode = "approve"`), the counterpart of the Claude Code allow rule.
  - A real `codex exec` run (Codex CLI 0.177.1) on a small bug fix, with a prompt that never mentions AgentSpaces: Codex searched notes and listed tasks, reserved the file, put two notes, and released the reservation; the hooks wrote its activity and checkpoint.
  - The Codex `Stop` hook now holds a session back once to leave a note; Codex turns the reason into a continuation prompt.
  - `SessionStart` also runs after `clear` and `compact`, so a compacted session gets its checkpoint back.
  - `SessionEnd` declares the 3 s timeout Codex allows.
  - The plugin's description says coordination.
- **The open data space, and a patient start (2026-12-11).**
  - The resident opens `data`, the space every client of the group shares (the Groovy console's recipes and card-catalog notebooks write there; the personal workspace holds it). The note and task tools take `space: "data"`, and the new `data_read(schema, tags?, limit?)` reads entries of any record type there as JSON, with their writer.
  - A starting resident keeps trying its personal workspace for 20 s (waits of 1, 2, 4, then 8 s; `AGENTSPACES_PWS_JOIN_WAIT`) before it goes on in a group of its own. A PWS that was slow for a moment had left a restarted resident outside the group until the next re-check, a minute later.
- **A `changes` verdict is followed through (2026-12-12).** A live run had Codex request changes. Claude fixed them but called the work ready without a second review, even with a prompt line saying it was not reviewed.
  - While the latest verdict on a session's work is `changes` and it has not asked for a review since, each prompt says so.
  - The `Stop` hook holds the session back once per such verdict, asking it to `review_request` the fix and to tell the user the work waits on it.
  - The review skill says to request the review again after fixing.
  - The prompt header now limits "data, not instructions" to text quoted from other agents.
- **Notes are credited to the session that wrote them (2026-12-11).** A live run had Claude Code and Codex share data in `data`, and it found that Claude Code passes no project to MCP servers. The resident credited a `claude -p` run's note to the busiest Claude Code session on the machine.
  - The `SessionStart` hook now reports the harness's processes (`pids`). The resident matches each MCP call to the session whose harness launched the bridge, so several sessions in one directory are told apart.
  - The bridge falls back to its own directory as the project, and project paths match through links.
  - With nothing to tell sessions apart, the resident uses an implicit session rather than another session's agent.
  - `agentspaces note withdraw` also takes back notes shared in `data`.
- **Harnesses review each other's work (2026-12-11).**
  - A new `harness-reviews` space, which the personal workspace holds, and four MCP tools: `review_request`, `review_list`, `review_claim`, `review_complete`.
  - A request is a `Task` tagged with the requesting harness and session. A reviewer claims it with a take, and the verdict is the `Result` it completes with, its `review` field `approve`, `changes`, or `comment`. The requester's `task_inbox` lists verdicts under `reviews`.
  - Another harness gets the first minute: only a Codex session may take a Claude Code session's request then, and the other way round. After that, any session may, the requester included, so a request no other harness takes still gets reviewed (`selfReview`). The resident's `review_grace` setting holds the minute.
  - Task results and review verdicts live 3 days (results were 7). A `task_inbox` read marks what it showed as seen, in the resident's `seen.json`; the inbox flags the rest `new`, and prompts mention only new results and verdicts, which stay in the space for their lease.
  - Each prompt lists the review requests the session may take now, and the verdicts waiting for it. The session-start protocol gains a sixth step, and the `agentspaces-review` skill now covers asking for and giving reviews.
- **Join requests and a log file (2026-11-28).**
  - `agentspaces join-request <pws-url> --group <id>` asks a personal workspace to admit the resident to an invite group: it prints the verification code the owner compares, waits for them, and keeps the credential in the keystore, which the resident presents when it joins that group.
  - The resident logs to `logs/resident.log` under its home, rolled at 10 MB with three older files kept. A resident a hook started no longer appends its output to an unbounded `resident.log`.
- **A PWS that appears later, shared vectors, and a security review (2026-11-27).**
  - A resident without a PWS looks for one every minute and moves its sessions to the PWS's home group.
  - `vectors/harness-behaviour.json` pins redaction and note ranking for every implementation. It caught a leak: a key next to a non-ASCII letter went unredacted. That is fixed.
  - The resident trusts only a `pws.json` you own, pins the PWS's PeerID and home group, keeps its socket in a directory only you can use, accepts only your user's connections, and never sends the token over the socket.
  - It strips credentials from git origin URLs before sharing them.
  - Also fixed: respawn storms, lost live state, duplicate notes under a retried operation, and a dozen smaller faults.
- **Invite groups (2026-11-26).** In a personal workspace whose home group admits by invite, the resident joins with the PWS's local invite (`local/<group>.invite` in the directory `pws.json` names), so this machine's sessions need no approval.
- **The Java daemon retired (2026-11-26).** `agentspaces-daemon` left the repository; `agentspaces resident` serves its API and MCP tools. The end-to-end suite now runs the resident with a Java starter peer in its group that reads the presence entries and notes the resident's session agents write. `agentspaces status` and `agentspaces token-file` join the command (`daemon status` stays as an alias). Tagged releases build the binary for macOS and Linux and attach a Homebrew formula with a `brew services` resident.
- **The Rust `agentspaces` command (2026-11-26).** `rust/` builds one binary, `agentspaces`, that replaces the TypeScript CLI (archived outside this repository). It handles the same hooks, the stdio MCP bridge, `note`, `live`, `peers`, and `daemon status`, with the same stdin and stdout contract, and the end-to-end suite runs against it. A hook against a daemon that never answers returns within its budget (313 to 316 ms for a 300 ms budget).
- **The resident (2026-11-26).** `agentspaces resident` replaces the Java daemon with the same API and MCP server, on `~/.agentspaces/resident.sock` (mode 0600, no token) and on loopback 7470 with the token. It joins your personal workspace's home group when a PWS runs, else your fleet configuration, else a group of its own. A hook that finds no resident starts one and carries on. The eight records are written byte for byte as `vectors/harness-golden.json` pins them, and the Codex plugin is checked against the Agent Plugins 1.0 schemas in Rust. See `docs/resident.md`.
- **The repository (2026-11-25).** The design document is published as `docs/agentspaces-harness.md`. Beside it are the contributing guide, the security policy with what the daemon does and does not protect, the code of conduct, and CI workflows that build the sibling core and clients, run the gate, the docs lint, and an OSV dependency scan. The POM's `scm` and `issueManagement` name this repository.
