# Antigravity harness

This folder adds native Google Antigravity support to the shared `agentspaces` binary, so an Antigravity
CLI session joins the same fleet as Claude Code, Codex and Grok sessions. It holds four things:

- the native Antigravity plugin;
- the adapter that reads Antigravity's hook payloads and writes the answers Antigravity expects;
- the setup commands;
- the hook payloads we captured, as test fixtures.

Everything else is shared with the other harnesses: the resident, the MCP bridge, and the tasks, notes,
reservations, artifacts and reviews.

## Build and install

From the repository root, build and install the binary, then install the plugin into the Antigravity CLI
(`agy`):

```sh
cargo install --locked --path harness/rust
agentspaces antigravity install --dry-run
agentspaces antigravity install
agentspaces antigravity status
```

The install works in three steps:

1. It stages the plugin under `$AGENTSPACES_HOME/antigravity/packages/<digest>/`, in the normal
   AgentSpaces home by default.
2. It runs `agy plugin validate --strict` on the staged plugin.
3. It installs the plugin with `agy plugin install`, which copies it to
   `~/.gemini/config/plugins/agentspaces`.

A receipt records the package digest, the client version, and the plugin's name, path and source as
`agy plugin list --json` reports them. Running the install again changes nothing. The install stops with
a diagnostic in three cases: a plugin named `agentspaces` exists without our receipt, `agy plugin list`
answers in an unfamiliar shape, or someone changed a staged file. Setup never rewrites your configuration
directly. A dry run writes nothing and starts no process.

Each new build of the plugin has a new digest. To upgrade, uninstall with the old binary first
(`agentspaces antigravity uninstall`), then replace the binary and install the new package. Uninstall
removes only our plugin and its receipt. A plugin you disabled in Antigravity still counts as ours.

To validate the package by hand:

```sh
agy plugin validate --strict harness/antigravity/plugin
```

## What each hook does

| Native event | What AgentSpaces does |
|---|---|
| SessionStart | Registers the session as `antigravity-<conversationId>`, sends a heartbeat, and injects the fleet context |
| PreInvocation | Sends a heartbeat and injects the fleet context when it has changed. On a turn's first model call (`invocationNum` 0), it sends the prompt to the resident, as Claude Code's and Codex's `UserPromptSubmit` hooks do. The resident shares the prompt only when live sharing allows it, redacts it, and answers with the notes, tasks and results that bear on it. The hook injects those too |
| PreToolUse | Reports the paths of attempted direct `write_file` and `edit_file` calls, and reserves those files. It returns overlap warnings and the file's context with the client's normal permissions: `allow`, which never approves a tool automatically |
| PostToolUse, PostInvocation | Sends a heartbeat. It does not claim that an attempted edit succeeded |
| Stop | Writes the session's checkpoint. It adds one continuation reminder only when the turn ended normally and idle: `NO_TOOL_CALL`, fully idle, and no continuation already active |

`AGENTSPACES_STOP_NOTE=0` turns the Stop reminder off.

### Repository, sharing and identity

Plugin commands run from the plugin's own folder, so the payload's `cwd` field sets the repository. When
a payload has several workspace roots and no `cwd`, the session has no repository. When an input is
missing or malformed, or the resident is unavailable, the hook returns Antigravity's quiet response.

`AGENTSPACES_LIVE=0` limits the hooks to heartbeats, with no prompts and no edits. Activity reports never
include file contents, final answers or transcripts, and the hooks never read the payload's
`transcriptPath`. The separate file cache can read and share file text on edits, and it has its own
controls, apart from live sharing; see [cache controls](../docs/live.md#the-file-cache). A write from the
shell needs an explicit reservation.

The MCP server runs as `agentspaces mcp --harness antigravity`. The bridge identifies a conversation by
an unambiguous process ancestry, or by the only session in the project. When several conversations share
a process, their calls go to a separate bridge-scoped session; the bridge never guesses the newest
conversation.

`SessionStart` fires once per conversation. It does not fire again when a conversation resumes in a new
process, so a resumed conversation keeps its first registration. Antigravity has no SessionEnd hook and no
hook before compaction, so a session's presence ends when its lease expires.

## Verification and troubleshooting

Check `agentspaces antigravity status` and `agy plugin list --json`, then confirm the enabled plugin and
its tools in `/mcp`. A passing validation or a receipt shows the package is in place. It does not show
that the MCP server connected, that the context reached the model, or that the model uses the tools.

When the resident does not know the routes for session context or for Stop, it is running an older build;
[upgrade and restart the resident](../docs/resident.md#upgrading-the-resident). Keep the ownership and
digest diagnostics, and any changed files, for inspection. The installer never overwrites a package it
does not own.

```sh
agentspaces antigravity uninstall --dry-run
agentspaces antigravity uninstall
```

Uninstall keeps the staged files, which never change, so client processes that still use them keep
working. For PATH, resident and group problems, see the
[shared troubleshooting table](../docs/plugins.md#troubleshooting).

## What we have checked

We checked the plugin against the Antigravity CLI `agy` 1.5.30 on 2026-12-12:

- `agy plugin validate --strict` passes with no findings.
- A throwaway plugin captured every hook's real payload. [fixtures/](fixtures/README.md) holds them with
  ids and paths replaced, and the adapter's tests normalize each one. The fields the adapter reads
  (`conversationId`, `cwd`, `workspacePaths`, `toolCall.name`, `toolCall.args.Path`, `invocationNum`,
  `lastUserInput`, `terminationReason`, `fullyIdle`, `continuationActive`) match what we observed.
- `agy plugin list --json` answers an array of `{name, enabled, version, source, path, skills}`.

With this plugin installed, we have not yet observed how the client shows the injected context and the
Stop reminder, the MCP tools in `/mcp`, whether the model uses the skills unprompted, two conversations in
one process, or an Antigravity session exchanging a task, an artifact and a review with Claude Code or
Codex. The Antigravity desktop app, the IDE and remote agents are not certified. The shared gate is
`../verify.sh`.
