# AgentSpaces Grok harness

This folder adds first-party Grok Build support to the shared `agentspaces` binary, so a Grok CLI session
joins the same fleet as Claude Code, Codex and Antigravity sessions. It is a standalone component,
`agentspaces-grok`, and it holds six things:

- the adapter that turns Grok's hook payloads into the common form the resident reads;
- the hook configuration;
- the coordination rule that Grok loads into every session;
- the four coordination skills;
- the setup commands;
- the hook payloads we captured from the Grok CLI, as test fixtures.

The resident and the MCP bridge are the same ones the other harnesses use.

## Build and setup

From the repository root:

```sh
cargo install --locked --path harness/rust
```

Put the installed `agentspaces` command and the first-party `grok` command on your PATH. AgentSpaces setup
asks for no API key and no model; Grok keeps those.

```sh
agentspaces grok install --dry-run
agentspaces grok install
agentspaces grok status
```

A dry run prints the plan. It starts no process and changes no file.

A real install first runs `grok inspect --json` and checks that the answer comes from the first-party
Grok CLI in the shape we expect. An unrelated or community CLI, or an answer in an unfamiliar shape,
stops the install with a diagnostic. The install writes four things:

| What it installs | Where Grok reads it |
|---|---|
| Twelve hook handlers, one per session or tool event, each with a 3-second timeout | `~/.grok/hooks/agentspaces.json` |
| The stdio MCP command, run with `--harness grok` | a marked `[mcp_servers.agentspaces]` block in `~/.grok/config.toml` |
| The rule Grok loads into every session, which asks the model to fetch the fleet context and follow the coordination steps | a marked block in `~/.grok/AGENTS.md` |
| The four coordination skills | `~/.grok/skills/agentspaces-*/SKILL.md` |

Setup edits your files with care:

- It parses the whole of `config.toml` before it adds its block, and it keeps your comments and every
  other byte as they were.
- It refuses to install when an MCP entry named `agentspaces` already exists, or when a file it would own
  is already there.
- When the TOML has a form that cannot take a separate stanza, setup stops and leaves your file
  unchanged.
- It keeps its backups and its ownership receipt in the `grok/` folder of the AgentSpaces home.
- When you have changed one of its files or blocks since the install, setup keeps your version.

After writing, setup asks Grok which components it loaded. Grok must report every hook, the rule, every
skill and the MCP server as found and enabled, each from the place setup wrote it. When that check fails,
setup keeps a pending receipt, so you can diagnose the problem, run the install again, or uninstall.

Setup treats three things as conflicts:

- AgentSpaces plugins or hooks that Grok imported from another client;
- an MCP server of the same name from another file, which hides ours;
- the same component registered twice.

To resolve a conflict, change only the component Grok loaded, through `/plugins`, `/hooks` or `/mcps`.
Then run `grok inspect --json` and setup again.

By default Grok imports the AgentSpaces Claude Code plugin from `~/.claude`. Grok would then run that
plugin's hooks and MCP server as `claude-code`. `grok plugin disable` does not reach imported plugins, so
list the plugin as disabled in `~/.grok/config.toml`:

```toml
[plugins]
disabled = ["agentspaces"]
```

If `disabled` already has entries, add `agentspaces` to the list and keep the others.

The installer leaves your Claude Code and Codex installations, and Grok's settings for importing them,
unchanged. Grok finding the server does not prove that the server connects or that its tools have
permission to run. Check those with `grok mcp doctor agentspaces --json` and the `/mcps` view. If you set
a custom `GROK_HOME`, it must be the same home that Grok itself reads.

```sh
agentspaces grok uninstall --dry-run
agentspaces grok uninstall
```

Uninstall removes only the content it installed and that you have not changed. It keeps your other text
and the backups. When you have changed a file or block it installed, uninstall keeps that content and
its receipt, and prints a diagnostic. Installing into your user profile is always a command you run;
building and testing never install anything.

To upgrade to a new package, uninstall with the old `agentspaces` binary before you replace it, then
install with the new one. When a receipt does not match the package digest, setup keeps it for you to
inspect. If the running resident does not know the new context routes, see
[upgrading the resident](../docs/resident.md#upgrading-the-resident).

## What each hook does

| Events | What AgentSpaces does |
|---|---|
| SessionStart, SessionEnd | Registers the session under its Grok identity and repository, and retires it at the end |
| UserPromptSubmit | Shares the prompt when live sharing allows it. Grok shows the model nothing this hook prints |
| PreToolUse | Records a known direct edit as attempted and reserves the file. Overlap warnings and the notes about the file reach the model as `additionalContext`. Grok's normal permission flow decides whether the tool runs, and `allow` never approves it automatically |
| PostToolUse, PostToolUseFailure, PermissionDenied | Replaces the attempted edit's summary with its outcome: completed, failed or denied |
| PreCompact, PostCompact | Writes the session's checkpoint before compaction, and sends a heartbeat after it |
| Stop | Writes the checkpoint, and shares the final text when live sharing allows it. See the note below the table |
| StopFailure, StopCancelled | Writes the checkpoint only |

The first Stop after edits the session has not yet reported to the group answers
`{"decision":"block"}` with a request for a note, once, as Claude Code's Stop hook does. It never does so
while `stopHookActive` is set, and `AGENTSPACES_STOP_NOTE=0` turns it off. Grok also fires a `Stop` at
session end, with `reason` set to `shutdown` or `channel_closed`; the hook ignores that one.

### Edits and identity

The hooks know these direct edit tools: `search_replace` (Grok's edit tool), `write`, `edit`, the
hashline form with a file path, and `apply_patch` (with a `patch` input). For a move, patch tracking
records both the source and the destination.

Only the attempt counts as an edit. Its completion, failure or denial updates the live entry and reserves
nothing more. When a tool's input is truncated or unknown, the hook records what it can read and does
not claim to have seen every file. A write from the shell needs an explicit reservation.

Each session's id is its Grok session id with a prefix, `grok-<sessionId>`. The `cwd` or `workspace`
field of the payload decides which repository the session belongs to. When the identity is missing or
contradicts itself, the hook does nothing and stays quiet, and it does the same when the resident cannot
answer. After a resident restart, the session's next event registers it again.

### Context for the model

Grok does not pass the output of `SessionStart` or `UserPromptSubmit` to the model. The rule therefore
asks the model to call `agentspaces__session_context` when it starts a real task, and again after a
resume or a compaction. The model then works through the usual tools for tasks, notes, reservations,
artifacts and reviews.

`session_context` answers only for the session that calls it. It returns up to 12,000 characters of
fleet context and the session's checkpoint, up to 4,000 characters of coordination guidance, and a
reminder of what to finish before stopping. It takes no arguments, so a caller cannot ask for another
session. It does not mark task results or review verdicts as read; only an explicit `task_inbox` call
does that.

### Attribution and sharing

The MCP bridge attributes a tool call to a Grok session only when the process ancestry matches one
registered session without doubt. When several sessions share a process, or the process is unknown, the
call goes to a separate bridge-scoped session, clearly labelled as such. The bridge never guesses the
newest conversation.

On the Grok CLI version we checked, the Stop reminder can ask the model for another turn. That turn does
not prove that the model finished the coordination steps.

The hooks capture prompt and final text only when Grok supplies them, and they never read private
transcript files. `AGENTSPACES_LIVE=0` stops the live reports of prompts, final text and edits. The
session's registration, heartbeats, checkpoints and compaction hooks carry on. The separate file cache
can still store file text. To turn it off, set `AGENTSPACES_CACHE=0` for the hooks, or `"cache": false`
in the repository's configuration, as [sharing controls](../docs/live.md#the-file-cache) describes.

## Verification and troubleshooting

- `agentspaces grok status` shows the files setup owns and whether Grok found and enabled each component.
- `grok inspect --json` shows where Grok loaded each component from.
- `grok mcp doctor agentspaces --json` diagnoses the MCP connection.
- `/skills`, `/hooks` and `/mcps` in Grok show which skills, hooks and tools are enabled.

When the server connects but has no `session_context` tool, an older resident is usually still running.
Installation, discovery, tool permission and the model choosing to use the tools are four separate
checks; see the [common troubleshooting table](../docs/plugins.md#troubleshooting).

## What we have checked

We checked this component against the Grok CLI `grok` 2.0.15 on 2026-12-12, with its bundled hook
documentation (`~/.grok/docs/user-guide/10-hooks.md`):

- A temporary hook file captured the real payloads. [fixtures/](fixtures/README.md) holds them with ids
  and paths replaced, and the adapter's tests normalize each one. The fields the adapter reads
  (`sessionId`, `cwd`, `toolName`, `toolInput.file_path`, `prompt`, `promptId`, `lastAssistantMessage`,
  `stopHookActive`, `reason`) match what we observed.
- Grok's edit tool is `search_replace`, and a `Stop` with `reason` `shutdown` fires beside `SessionEnd`.
- `grok inspect --json` lists a hook file's handlers one per command. It lists an imported Claude Code
  plugin as an enabled plugin, with its hooks and MCP server.

The fixtures have no `PreCompact.json`, because no session reached compaction. With the component
installed, we have not yet observed the model using the skills unprompted, two conversations in one
process, or a Grok session exchanging a task, an artifact and a review with Claude Code or Codex. The
Agents Window, cloud workers and managed ACP are not certified. Run `../verify.sh` for the shared
regression gate.
