# The plugins and the MCP server

Written for: developers who run Claude Code or Codex and want their sessions to coordinate: tasks, artifacts, reservations, and shared memory.

Each plugin wires three things, all of which call the `agentspaces` command, which must be on `PATH`:

- the hooks of [hooks.md](hooks.md): the session events, and the prompt, edit, plan, and turn events
  that keep it alive and share its work when [live working state](live.md) is on;
- the `agentspaces` MCP server, `agentspaces mcp --harness <harness>`, a stdio server bridged to the
  resident's MCP endpoint;
- four skills:
  - `agentspaces-coordinate`: work through the group's spaces (tasks, artifacts, reservations,
    notes), and the trust rule for tasks from other machines;
  - `agentspaces-memory`: when to search notes, when to share one, and how to cite it;
  - `agentspaces-delegate`: write a task another agent can finish without this conversation;
  - `agentspaces-review`: check a task result's evidence before relying on it.

## Claude Code

The repository is a Claude Code marketplace (`.claude-plugin/marketplace.json`). Add it from GitHub,
or from a clone by its path:

```sh
claude plugin marketplace add badmonkeyai/agentspaces-pws   # or /path/to/agentspaces-pws
claude plugin install agentspaces@agentspaces
```

The plugin's hooks and MCP server call `agentspaces`, so put the `agentspaces` binary on your `PATH` first, as the
README's quick start says.

Or load it for one session: `claude --plugin-dir plugins/claude-code`. The MCP tools are named
`mcp__plugin_agentspaces_agentspaces__<tool>` in permission rules.

## Codex

**The Codex CLI.** One command wires the CLI to the resident:

```sh
agentspaces codex install          # --dry-run shows what it would change; status and uninstall too
```

It writes the three parts into your own files, keeping what is there and copying each file it changes to
`<file>.agentspaces-backup` first:

- the hooks, merged into `$CODEX_HOME/hooks.json` (default `~/.codex/hooks.json`);
- the MCP server, as `[mcp_servers.agentspaces]` in `$CODEX_HOME/config.toml`, with
  `default_tools_approval_mode = "approve"` so its own tools run without a prompt (as the Claude Code allow
  rule does; without it, `codex exec` refuses every call);
- the skills, in `~/.agents/skills/`.

Then start Codex, open `/hooks`, and trust the AgentSpaces hooks: Codex runs a new or changed hook only once
you have trusted it. Running `install` again replaces only its own entries; `uninstall` removes only them.

**Codex desktop.** The repository is also a Codex marketplace (`.agents/plugins/marketplace.json`) holding
the Agent Plugins 1.0 package in `plugins/codex`: `codex plugin marketplace add /path/to/agentspaces-pws`,
then install AgentSpaces from the plugin browser. Codex runs a plugin's hooks only for plugins installed by
hand in Codex desktop, and a plugin with hooks cannot be listed in the public plugin directory.

**What Codex gets.** The same tools and skills as Claude Code, and the same hooks: the opening context at
`startup`, `resume`, `clear`, and `compact` (a compacted session gets its checkpoint back), the per-prompt
block, notes and reservations before an `apply_patch`, the plan from `update_plan`, the checkpoint before a
compaction, and the `Stop` gate, which Codex turns into a continuation prompt.

Native [Grok](../grok/README.md) and [Antigravity](../antigravity/README.md) components use the same MCP tools with their own harness identity. Their hook fixtures are payloads captured from the clients (`agy` 1.5.30, `grok` 2.0.15). Grok's PreToolUse context and Stop reminder reach its model; for the rest it retrieves context through `session_context`, because Grok shows the model nothing its SessionStart and UserPromptSubmit hooks print.

## The tools

| Tool | What it does |
|---|---|
| `session_context()` | Bounded caller-scoped fleet/checkpoint context and advisory completion information; does not mark inbox results or verdicts read |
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
| `space_create(name, purpose, kinds?)`, `space_list()` | Creates a space for a piece of work (`team-` and 1 to 40 lowercase letters, digits, or hyphens; 16 a group), described by a `SpaceInfo` in `harness-spaces`; the personal workspace opens it within about 15 seconds and keeps what is written there |

The task tools and `space_put` and `space_search` take an optional `space`: `data`, the group's open space, or a
created space's name.

Rules the tools keep:

- A task from another machine is marked so, and the skill tells the model to show its brief to the
  user before acting on it: a brief is written to be acted on, so it is another party's instruction.
- Files are shared from, and saved to, the session's directory only.
- Everything read from the group comes back framed as data written by others.

The resources: `agentspaces://notes` (the newest notes), `agentspaces://notes/{id}`, `agentspaces://live`
(every live session), and `agentspaces://live/{session}` (one session's recent activity), all JSON.

## Whose agent writes

An MCP server does not know its harness's session id, so the resident finds the session:

1. the session whose harness launched the bridge: the `SessionStart` hook reports the harness's
   processes above it (`pids`), and the bridge sends its parent process, which is that harness. This
   tells apart several sessions in one directory;
2. else the latest session of that harness in the project directory. The project comes from
   `--project`, `AGENTSPACES_PROJECT`, `CLAUDE_PROJECT_DIR`, or else the bridge's own directory, which
   the harness sets to the project. A directory named through a link, such as `/tmp` on macOS, matches;
3. else, with no project, the harness's only session;
4. else an implicit session for that MCP server. It never writes as another session's agent.

Every tool call also counts as a heartbeat for the session it lands on.

A live run on 2026-12-11 found the old rule wrong: Claude Code passes no `CLAUDE_PROJECT_DIR` to MCP
servers, so a `claude -p` run's note was credited to the busiest Claude Code session on the machine.
