# Four harness integrations and the MCP server

Written for: developers using Claude Code, Codex, Antigravity CLI or first-party Grok Build with AgentSpaces.

All four integrations connect hooks and an MCP server to the same `agentspaces` resident. They share tasks, notes, reservations, artifacts and reviews, with four coordination skills. Their lifecycle events and model-context channels differ; use the installation path for your client below.

## Install the shared command

Commands on this page run from the **agentspaces-pws repository root**, with `agentspaces-rust` checked out beside it as described in [CONTRIBUTING.md](../../CONTRIBUTING.md):

```sh
cargo install --locked --path harness/rust
agentspaces --version
agentspaces status
```

Put Cargo's binary directory on the PATH visible to your coding client, including a client started from a desktop launcher. The binary needs no Java or Node runtime. The optional Java PWS hosts the shared group; see [running the PWS](../../docs/running.md). The resident can also join a fleet or found its own group.

The first hook/MCP call may start the resident without waiting for it. If the first session has no context, retry after `agentspaces status` answers. Updating the executable does not update an already running resident: see [upgrading the resident](resident.md#upgrading-the-resident).

## Choose an integration

| Client | Install path | Model context | Completion reminder |
|---|---|---|---|
| [Claude Code](#claude-code) | Marketplace plugin | Opening/per-prompt context and pre-edit notes | Stop block after unreported edits or a changes verdict |
| [Codex](#codex) | Owned CLI setup; desktop marketplace package | Opening/per-prompt context and pre-edit notes | Stop block interpreted as continuation |
| [Antigravity CLI](#antigravity-cli) | Native `agy` plugin through owned setup | Native injection on start/invocation and pre-edit reason | Continue only for normal idle completion |
| [Grok Build CLI](#grok-build-cli) | Owned native hooks, MCP, rule and skills | Rule requests `session_context`; pre-edit context also supported | Native Stop block on the checked 2.0.15 contract |

Use one activation path per client. Installing hooks manually alongside a plugin duplicates reports. Antigravity App/IDE and Grok Agents Window are separate, uncertified surfaces. Client version/fixture evidence and remaining live gates are recorded in their linked guides.

## Claude Code

Install from the repository-root marketplace:

```sh
claude plugin marketplace add badmonkeyai/agentspaces-pws
claude plugin install agentspaces@agentspaces
claude plugin list
```

For a local marketplace, replace the GitHub name with `/absolute/path/to/agentspaces-pws`, not `harness/`. For a one-session source checkout test, run `claude --plugin-dir ./harness/plugins/claude-code` from the repo root. Choose that or marketplace activation, not both.

Open `/plugin` to confirm the plugin is enabled and `/mcp` to check its server. Review the client's trust/tool prompts. Tools use `mcp__plugin_agentspaces_agentspaces__<tool>` in permission rules. Start a new session after changing installation. [Claude plugin management](https://code.claude.com/docs/en/plugins/install) describes scope and reload behavior.

Update with `claude plugin update agentspaces@agentspaces`. Remove with `claude plugin uninstall agentspaces@agentspaces` at the scope you installed; project installations may need `--scope project`. Remove any separately installed manual hook entries yourself. Plugin removal does not uninstall the shared binary or remove fleet records.

## Codex

For the CLI:

```sh
agentspaces codex install --dry-run
agentspaces codex install
agentspaces codex status
```

Setup merges hooks into `$CODEX_HOME/hooks.json` and a server into `$CODEX_HOME/config.toml` (default home `~/.codex`), and installs four skills in `~/.agents/skills/`. Changed hook/config files are backed up as `<file>.agentspaces-backup`. The MCP stanza sets `default_tools_approval_mode = "approve"` for this server. Inspect the dry run and generated configuration to understand the installed approval behavior.

Open `/hooks` and trust each new/changed hook before expecting it to run. Check the MCP server and tool availability in the client. `agentspaces codex status` checks local configuration presence; it does not prove hook trust or successful model calls.

### Codex desktop and removal

The repo root also contains `.agents/plugins/marketplace.json`, pointing to `harness/plugins/codex`. Add `/absolute/path/to/agentspaces-pws` with `codex plugin marketplace add`, then install AgentSpaces in the supported plugin browser. The CLI setup is the documented hook-wiring path for CLI use; do not assume plugin discovery alone activates hooks on every Codex surface. See [Codex plugin availability](https://developers.openai.com/codex/plugins/).

Rerun CLI setup to refresh its managed entries after updating the binary. To remove them:

```sh
agentspaces codex uninstall --dry-run
agentspaces codex uninstall
```

Uninstall also removes the four named skills from the shared `~/.agents/skills/` location. If other clients rely on those files, restore their skills afterward. For desktop activation, disable/uninstall the package in its plugin browser instead. Review local edits before install/uninstall; Codex setup replaces its managed skill content and is not the receipt-based native installer described below.

## Antigravity CLI

With first-party `agy` on PATH:

```sh
agentspaces antigravity install --dry-run
agentspaces antigravity install
agentspaces antigravity status
agy plugin list --json
```

The [Antigravity guide](../antigravity/README.md) covers immutable package staging, native validation, ownership receipts, plugin discovery and remaining live acceptance. The checked client is `agy` 1.5.30. Its six native events use `conversationId`, not Claude/Codex payloads. Check the plugin is enabled and its tools are available in `/mcp`; installed files alone do not establish model adoption.

Remove with `agentspaces antigravity uninstall --dry-run`, then `agentspaces antigravity uninstall`. If package content changes, uninstall with the **old binary before replacing it**, then install with the new binary. A digest/receipt mismatch is a diagnostic to inspect, not an instruction to delete user content. Modified staged files and foreign same-name plugins are preserved.

## Grok Build CLI

Use the first-party `grok` coding client, not a community CLI or a Grok model inside another harness:

```sh
agentspaces grok install --dry-run
agentspaces grok install
agentspaces grok status
grok inspect --json
grok mcp doctor agentspaces --json
```

The [Grok guide](../grok/README.md) covers the native hooks, owned TOML server block, global rule and skills. The checked client is `grok` 2.0.15. `SessionStart` and `UserPromptSubmit` output do not inject context; the rule requests `agentspaces__session_context` at task start/resume. Its pre-edit context and Stop block use a separate native response contract.

### Grok compatibility and removal

Grok may automatically import the AgentSpaces Claude plugin, whose commands identify themselves as `claude-code`. Resolve that **inside Grok** before native setup. On the checked build, imported plugins are excluded with an entry in the existing `~/.grok/config.toml` table:

```toml
[plugins]
disabled = ["agentspaces"]
```

Merge the name into an existing list; do not create a duplicate table or discard other entries. This leaves Claude's installation intact. `grok inspect --json` shows effective origins; `/hooks`, `/skills` and `/mcps` show enabled components. The native installer refuses duplicates and shadowed/foreign origins.

Remove with `agentspaces grok uninstall --dry-run`, then `agentspaces grok uninstall`. Unchanged owned files/blocks are removed; user modifications, unrelated TOML/comments and backups remain. If a package upgrade changes the owned digest, uninstall using the old binary before replacing it. Keep any deliberate compatibility exclusion until you decide whether Grok should import the Claude plugin again.

## Verify coordination

Start sessions from the same repository, confirm `agentspaces status` lists their correct harnesses and group, then retrieve `session_context` through each client's MCP tools. Open a harmless task with another session active: it should discover shared work/notes, claim or publish work, reserve paths, and report evidence and reviews. `agentspaces usage` helps distinguish model-written records from hook-written presence/checkpoints; presence alone is not adoption.

All integrations share the four skills: `agentspaces-coordinate`, `agentspaces-memory`, `agentspaces-delegate` and `agentspaces-review`. Live sharing and the independent file cache have different switches; read [live.md](live.md) before choosing what to share.

## The tools

| Tool | What it does |
|---|---|
| `session_context()` | Bounded caller-scoped fleet/checkpoint context and completion guidance; does not mark inbox results or verdicts read |
| `space_search(query, tags?, repo?, limit?)` | Notes ranked by meaning, each with who wrote it (harness, session, agent) and when |
| `space_get(id)` | One note |
| `space_put(title, text, tags?, refs?, path?, ttl?)` | Shares a note; secrets are redacted first |
| `peer_discover(capability?, query?)` | The fleet's agents, coding sessions included, with their capabilities |
| `live_sessions(repo?)` | What each coding session is doing now: plan, last turn, last prompt, files being edited ([live.md](live.md)) |
| `live_activity(session?, repo?, kind?, limit?)` | Sessions' recent plans, turns, prompts, and edit notes, newest first |
| `task_publish(title, brief, acceptance?, requires?, inputs?, ref?, parent?, ttl?)` | Hands work to the group as a `Task` in `harness-tasks`; 7 days to be claimed by default |
| `task_list(status?, repo?, limit?)` | Open tasks (`open`), or results of finished ones (`done`), each with its publisher and `fromThisMachine` |
| `task_inbox()` | Results of the tasks this session published, verdicts on its review requests, and the tasks it holds |
| `task_claim(id, lease?)` | Takes a task for this session, for 15 minutes by default; one claimant only |
| `task_update(id, status, note?, percent?, artifacts?, commits?, tests?)` | `progress` writes a `Progress` and renews the claim; `completed` or `failed` finishes it with a `Result`, written in the same step |
| `review_request(title, brief, criteria?, artifacts?, commits?, ref?, task?)` | Asks for a review of this session's work, as a `Task` in `harness-reviews` tagged with the requesting harness and session |
| `review_list(repo?)` | Open review requests, newest first, each saying who asked and whether this session may take it now |
| `review_claim(id)` | Takes a review request, one reviewer only. During the first minute only a session of another harness may; then any session, the requester included (`selfReview`) |
| `review_complete(id, verdict, summary, findings?)` | Finishes the review with a `Result` whose `review` is `approve`, `changes`, or `comment`; the requester's `task_inbox` lists it under `reviews` |
| `reserve(path, purpose?, lease?)`, `release(id)` | Says which file, worktree (`worktree:`), or environment (`env:`) this session works on; refused while another session holds it; advisory |
| `publish_content(path, name?, task?, kind?)` | Shares a file under the session's directory through the content swarm, with the `harness.*` attributes; answers its root |
| `list_content(task?, kind?, query?, limit?)`, `describe_content(root)` | The group's artifacts, and one artifact's manifest and holders |
| `read_content(root, maxChars?, offset?)` | Up to 20,000 characters of a text artifact, fetched first |
| `fetch_content(root, path?, overwrite?)` | Fetches an artifact, every piece verified, and saves it under the session's directory |
| `data_read(schema, tags?, limit?)` | Entries of one record type in the open `data` space, whoever wrote them (the Groovy console, other programs, other sessions), newest first, as JSON with the writer; values over 8,000 characters cut |
| `cache_get(path, max_chars?)` | The data cache (D14): the current copy of a file in this repository, or of a derived entry by its key: its text, whether it matches the file on disk, who cached it, and the other versions. A file reserved by a session: that session's copy is current |
| `cache_put(path, text?, summary?, of?, ttl?)` | Caches derived text under a key (a parse, a summary, test output), or with no `text` the file at `path` as it is; 60 minutes by default; [independent cache controls](live.md#the-file-cache) |
| `space_create(name, purpose, kinds?)`, `space_list()` | Creates a space for a piece of work (`team-` and 1 to 40 lowercase letters, digits, or hyphens; 16 a group), described by a `SpaceInfo` in `harness-spaces`; the personal workspace opens it within about 15 seconds and keeps what is written there |

The task tools and `space_put` and `space_search` take an optional `space`: `data`, the group's open space, or a
created space's name.

The hooks cache files without the model asking: each file a session reads (`Read` in Claude Code, `read_file` in
Grok) as `source`, each file it edits as `source` just before and `edited` just after (all four harnesses). Codex
reads through its shell, which no hook sees, and Antigravity's read tool is not hooked yet, so their reads are cached
only when the model calls `cache_put`. Each cached copy is an `aspace:harness/Data@1` entry in the `data` space for 60
minutes by default; use `cache_get` to inspect available copies and their provenance.

Rules the tools keep:

- A task from another machine is marked so, and the skill tells the model to show its brief to the
  user before acting on it: a brief is written to be acted on, so it is another party's instruction.
- Files are shared from, and saved to, the session's directory only.
- Everything read from the group comes back framed as data written by others.

The resources: `agentspaces://notes` (the newest notes), `agentspaces://notes/{id}`, `agentspaces://live`
(every live session), and `agentspaces://live/{session}` (one session's recent activity), all JSON.

## Whose agent writes

The MCP bridge sends harness, project and parent-process identity. It does not accept an arbitrary conversation id from a model tool call. The resident's attribution differs by adapter:

| Harness | Resolution when the bridge calls |
|---|---|
| Claude Code / Codex | Registered process ancestry, then latest related project session, then sole session without project, otherwise an implicit bridge session |
| Antigravity | Unique matching ancestry; absent a PID match, a unique related conversation; ambiguity uses bridge scope |
| Grok | Unique matching registered ancestry; unknown/shared process identity uses bridge scope |

The project comes from `--project`, `AGENTSPACES_PROJECT`, `CLAUDE_PROJECT_DIR`, or bridge cwd. Canonical linked directories are matched. `session_context` reports `conversation` or `bridge-scoped`; do not claim exact conversation ownership in the latter case. Calls that resolve a session renew its heartbeat.

## Troubleshooting

| Symptom | Check |
|---|---|
| Plugin installed, no hooks/tools | Confirm the client can find `agentspaces` on PATH, enabled components and hook trust; start a new session |
| Native context route missing / unknown `session_context` | Upgrade and [restart the resident](resident.md#upgrading-the-resident), then start/retry the client session |
| No opening context on first launch | Resident autostart is asynchronous; wait for status, then retry. In Grok explicitly call `session_context` |
| Grok appears as Claude / duplicate reports | Inspect imported components and apply the Grok-scoped exclusion above; avoid manual + plugin duplication |
| Native setup refuses a receipt/digest/modified file | Keep it for inspection; use the owning old binary for planned uninstall/upgrade and preserve your edits |
| Context exists, no voluntary task/note calls | Check skill/rule discovery and tool permissions; installed/discovered/connected/model-used are separate states |
| Wrong fleet group | Check PWS discovery and resident group selection in [resident.md](resident.md#which-group-it-joins) |
| No live activity, or unexpected cached files | Check [live and cache controls](live.md); turning off one does not turn off the other |

For bounded hook failures, set `AGENTSPACES_DEBUG=1` and inspect the resident log. Installation/status commands do not authorize a paid model test; perform native adoption checks in your normal authorized client session.
