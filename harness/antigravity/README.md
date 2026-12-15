# Antigravity harness

Native Google Antigravity integration for the shared `agentspaces` binary. This folder owns the native plugin, payload/output adapter, setup component and the hook fixtures. The shared binary reuses the existing resident, MCP bridge, tasks, notes, reservations, artifacts and reviews.

## Build and install

From the repository root, build and install the binary, then install the plugin into the Antigravity CLI (`agy`):

```sh
cargo install --locked --path harness/rust
agentspaces antigravity install --dry-run
agentspaces antigravity install
agentspaces antigravity status
```

Installation stages the plugin under `$AGENTSPACES_HOME/antigravity/packages/<digest>/` (the normal AgentSpaces home by default), runs `agy plugin validate --strict` on it, and installs it with `agy plugin install`, which copies it to `~/.gemini/config/plugins/agentspaces`. A receipt records the package digest, the client version and the plugin's name, path and source as `agy plugin list --json` reports them. Installing again is idempotent; a plugin named `agentspaces` without our receipt, an unfamiliar list response, or a modified staged file fails with a diagnostic. No user configuration is rewritten directly. Dry run writes nothing and starts no process.

A new build of the plugin has a new digest: uninstall with the old binary first (`agentspaces antigravity uninstall`), then replace the binary and install the new package. Uninstall removes only our plugin and its receipt; disabling the plugin in Antigravity does not make it look foreign.

Validate the package by hand with:

```sh
agy plugin validate --strict harness/antigravity/plugin
```

## Behavior and limits

| Native event | AgentSpaces behavior |
|---|---|
| SessionStart | Register `antigravity-<conversationId>`, heartbeat, and inject the fleet context |
| PreInvocation | Heartbeat and inject changed fleet context. On a turn's first model call (`invocationNum` 0) the prompt goes to the resident as Claude Code's and Codex's `UserPromptSubmit` does: shared only when live sharing allows, redacted, and answered with the notes, tasks and results that bear on it, which are injected too |
| PreToolUse | Report attempted direct `write_file`/`edit_file` paths (reserving the file); return overlap and file context with the normal client permissions (`allow`, never auto-approve) |
| PostToolUse / PostInvocation | Heartbeat; no claim that an attempted edit succeeded |
| Stop | Write the session's checkpoint; a bounded continuation reminder only for normal idle completion (`NO_TOOL_CALL`, fully idle, no continuation active) |

The payload's `cwd` sets the repository, because plugin commands run from the plugin directory. Several workspace roots without a `cwd` stay unscoped. Missing or malformed inputs and an unavailable resident return the quiet native response. `AGENTSPACES_LIVE=0` sends heartbeats only (no prompt, no edit). Activity reports omit file contents, final answers and transcripts; the payload's `transcriptPath` is never read. The separate file cache can read and share file text on edits; its controls are independent of live sharing. See [cache controls](../docs/live.md#the-file-cache). Shell writes need explicit reservations.

MCP uses `agentspaces mcp --harness antigravity`. Unambiguous process ancestry or a unique project session identifies a conversation; when several conversations share a process, calls fall back to a separate bridge-scoped session rather than the newest conversation. `SessionStart` fires once per conversation, not when a conversation is resumed in a new process, so a resumed conversation keeps its first registration. There is no SessionEnd or pre-compaction hook: presence expires by lease.

## Verification and troubleshooting

Check `agentspaces antigravity status` and `agy plugin list --json`, then confirm the enabled plugin and tools in `/mcp`. A validation pass or receipt does not prove a connected MCP server, delivered context or model adoption. For missing context/Stop routes, [upgrade and restart the resident](../docs/resident.md#upgrading-the-resident). Keep ownership/digest diagnostics and modified files for inspection; the installer does not overwrite foreign packages.

```sh
agentspaces antigravity uninstall --dry-run
agentspaces antigravity uninstall
```

Uninstall retains immutable staged bytes so existing client processes can still reference them. See the [shared troubleshooting table](../docs/plugins.md#troubleshooting) for PATH, resident and group issues.

## Validation status

Checked against the Antigravity CLI `agy` 1.5.30 on 2026-12-12:

- `agy plugin validate --strict` passes with no findings.
- A throwaway plugin captured every hook's real payload; [fixtures/](fixtures/README.md) holds them with ids and paths replaced, and the adapter's tests normalize each one. The field names the adapter reads (`conversationId`, `cwd`, `workspacePaths`, `toolCall.name`, `toolCall.args.Path`, `invocationNum`, `lastUserInput`, `terminationReason`, `fullyIdle`, `continuationActive`) are as observed.
- `agy plugin list --json` answers an array of `{name, enabled, version, source, path, skills}`.

Not yet observed with this plugin installed: how the client renders injected context and the Stop continuation, the MCP tools in `/mcp`, whether the model uses the skills unprompted, two conversations in one process, and an Antigravity task, artifact and review exchanged with Claude Code or Codex. The App/IDE and remote agents are not certified. The shared gate is `../verify.sh`.
