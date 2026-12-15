# AgentSpaces Grok harness

First-party Grok Build support for the shared `agentspaces` binary. This standalone `agentspaces-grok` component owns native normalization, hook configuration, coordination rule, four skills, setup and fixtures captured from the Grok CLI. It reuses the existing resident and MCP services.

## Build and setup

From the repository root:

```sh
cargo install --locked --path harness/rust
```

Put the installed `agentspaces` and first-party `grok` commands on PATH. No API key or model selection belongs in AgentSpaces setup.

```sh
agentspaces grok install --dry-run
agentspaces grok install
agentspaces grok status
```

Dry run prints a plan without starting processes or changing files. Actual installation first requires the first-party `grok inspect --json` contract; an unrelated/community CLI or unfamiliar schema produces a diagnostic. It installs:

| Owned content | Native location |
|---|---|
| Twelve bounded lifecycle/tool handlers | `~/.grok/hooks/agentspaces.json` |
| Stdio MCP command with `--harness grok` | Marked `[mcp_servers.agentspaces]` block in `~/.grok/config.toml` |
| Always-loaded context/workflow rule | Marked block in `~/.grok/AGENTS.md` |
| Four coordination skills | `~/.grok/skills/agentspaces-*/SKILL.md` |

Setup parses the complete TOML before adding the exact managed block; comments and unrelated bytes remain intact. Existing same-name MCP entries and owned-path collisions are refused. TOML forms that cannot accept a separate stanza are rejected without rewriting user content. Backups and ownership receipt live under the AgentSpaces home's `grok/` directory. Modified owned files/blocks are preserved. An installation with failed effective discovery retains a pending receipt for diagnosis, retry or uninstall.

After writing, setup requires effective discovery of every hook, rule, skill and native MCP origin. Imported AgentSpaces plugins/hooks, shadowed MCP origins and duplicate registrations are conflicts. Resolve only the Grok-loaded component through `/plugins`, `/hooks` or `/mcps`, then rerun `grok inspect --json` and setup. Grok imports the AgentSpaces Claude Code plugin from `~/.claude` by default, which would run its hooks and MCP server as `claude-code`; `grok plugin disable` does not reach imported plugins, so list it in `~/.grok/config.toml` instead:

```toml
[plugins]
disabled = ["agentspaces"]
```

Merge `agentspaces` into any existing disabled list without replacing its other entries. The installer leaves Claude/Codex installations and compatibility settings unchanged. Discovery does not prove connectivity or tool permission: run `grok mcp doctor agentspaces --json` and inspect `/mcps` separately. A custom `GROK_HOME` must agree with native discovery.

```sh
agentspaces grok uninstall --dry-run
agentspaces grok uninstall
```

Uninstall removes unchanged owned content only, preserving unrelated text and backups. Modified owned content and its receipt are retained with diagnostics. User profile installation is explicit; building/testing does not install it.

For a package-content upgrade, uninstall with the old `agentspaces` binary before replacing it, then install with the new one. A receipt/digest mismatch is retained for inspection. See [resident upgrades](../docs/resident.md#upgrading-the-resident) if the running resident lacks the new context routes.

## Native behavior

| Events | Behavior |
|---|---|
| SessionStart / SessionEnd | Native Grok identity, repository registration and retirement |
| UserPromptSubmit | The prompt, shared when live sharing permits (Grok shows the model nothing this hook prints) |
| PreToolUse | Known direct-edit paths recorded as attempted, reserving the file; overlap warnings and the notes about the file reach the model as `additionalContext`; the normal permission flow decides (`allow` never auto-approves) |
| PostToolUse / PostToolUseFailure / PermissionDenied | Completed, failed or denied edit outcome replaces its attempted summary |
| PreCompact / PostCompact | Existing checkpoint before compaction; heartbeat afterward |
| Stop | Checkpoint, and the final text when live sharing permits. The first Stop after edits that left nothing for the group answers `{"decision":"block"}` with a request for a note, once, as Claude Code's does; never while `stopHookActive`, and `AGENTSPACES_STOP_NOTE=0` turns it off. The `Stop` Grok fires at session end (`reason` `shutdown` or `channel_closed`) is ignored |
| StopFailure / StopCancelled | Checkpoint only |

Known direct tools are `search_replace` (Grok's edit tool), `write`, `edit`, the hashline file-path form and `apply_patch` (`patch` input). Only the attempt counts as an edit; its completion, failure or denial updates the live entry and reserves nothing. Patch tracking includes source and destination of moves. Truncated/unknown inputs do not claim exhaustive tracking; shell writes require explicit reservations. Native ids are scoped as `grok-<sessionId>`. Payload cwd/workspace determines repository scope. Missing/contradictory identity fails quietly, as do unavailable resident operations; a subsequent activity can re-register after resident restart.

`SessionStart` and `UserPromptSubmit` output does not reach the model, so the native rule asks the model to call `agentspaces__session_context` at substantive task start and after resume/compaction, then use the existing task/note/reservation/artifact/review workflow. The shared tool returns bounded context, checkpoints and advisory completion information for its caller. It accepts no session override and does not acknowledge inbox results/verdicts. Explicit `task_inbox` remains the delivery acknowledgement.

MCP attribution requires an unambiguous registered process ancestry match for Grok. Shared or unknown process identity uses a clearly labelled bridge-scoped session; the newest conversation is never substituted. On the checked Grok CLI, the native Stop reminder can request another turn; it does not establish that the model has completed the coordination workflow. Prompt/final text is captured only when supplied, and private transcript files are never read. `AGENTSPACES_LIVE=0` suppresses live prompt/final/edit reports while lifecycle/compaction continue. The separate file cache can still store file text; use `AGENTSPACES_CACHE=0` on hooks or `"cache": false` in the repo configuration as described in [sharing controls](../docs/live.md#the-file-cache).

## Verification and troubleshooting

Use `agentspaces grok status` for owned files and effective discovery, `grok inspect --json` for origins, and `grok mcp doctor agentspaces --json` for connection diagnosis. Check enabled skills/hooks/tools in `/skills`, `/hooks` and `/mcps`. Missing `session_context` on an otherwise connected server usually means an older resident is still running. Installation, discovery, tool permission and voluntary model use are separate checks; see the [common troubleshooting table](../docs/plugins.md#troubleshooting).

## Evidence and remaining acceptance

Checked against the Grok CLI `grok` 2.0.15 on 2026-12-12, with its bundled hook documentation (`~/.grok/docs/user-guide/10-hooks.md`):

- A temporary hook file captured the real payloads; [fixtures/](fixtures/README.md) holds them with ids and paths replaced, and the adapter's tests normalize each one. The fields the adapter reads (`sessionId`, `cwd`, `toolName`, `toolInput.file_path`, `prompt`, `promptId`, `lastAssistantMessage`, `stopHookActive`, `reason`) are as observed.
- Grok's edit tool is `search_replace`, and a `Stop` with `reason` `shutdown` fires beside `SessionEnd`.
- `grok inspect --json` lists a hook file's handlers one per command, and an imported Claude Code plugin as an enabled plugin with its hooks and MCP server.

`PreCompact.json` is not in the fixtures: compaction was not triggered. Not yet observed with the native component installed: the model using the skills unprompted, two conversations in one process, and a Grok task, artifact and review exchanged with Claude Code or Codex. The Agents Window, cloud workers and managed ACP are not certified. Run `../verify.sh` for the shared regression gate.
