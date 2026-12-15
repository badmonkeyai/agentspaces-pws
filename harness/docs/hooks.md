# Wiring the hooks

Written for: developers wiring Claude Code, Codex, Antigravity CLI or Grok Build CLI into AgentSpaces.

Use the [four-harness installation guide](plugins.md) for normal setup. The examples below are manual alternatives to plugin/setup activation; do not enable both copies. `agentspaces hook <harness> <event>` reads a native JSON payload on stdin and returns that client's response shape.

## Lifecycle and output differences

| Client | Context delivery | End / compaction | Completion |
|---|---|---|---|
| Claude Code | Opening/per-prompt/pre-edit `additionalContext` | SessionEnd retires; PreCompact snapshots | Stop block after unreported edits or unresolved changes review |
| Codex | Opening/per-prompt/pre-edit context | SessionEnd retires; PreCompact snapshots | Stop block becomes a continuation prompt |
| Antigravity | `injectSteps` on start/invocation; pre-edit reason | No native SessionEnd/PreCompact; presence expires, Stop snapshots | Native continue only for normal idle completion, never cancellation/error or an active continuation |
| Grok 2.0.15 | Pre-edit `additionalContext`; rule requests MCP `session_context` for start/resume | SessionEnd retires; PreCompact snapshots | Native Stop block; failure/cancel snapshots only, shutdown Stop ignored |

Grok SessionStart/UserPromptSubmit stdout is not model context. Antigravity's six events and Grok's twelve events have their own payload keys and handlers; substituting `claude-code` command strings mislabels sessions. See [Antigravity](../antigravity/README.md) and [Grok](../grok/README.md) for shipped native configuration and fixture evidence.

Handled session activity and MCP calls that resolve a caller renew its presence. A session idle for
`agentspaces.harness.presence.lease` (5 minutes) drops out of other sessions' context until its next
activity; its agent stays registered until SessionEnd, where supported, or `session.ttl` (24 hours).

## Claude Code

`~/.claude/settings.json` for every project, or `.claude/settings.json` in one repository:

```json
{
  "hooks": {
    "SessionStart":     [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code SessionStart" }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code UserPromptSubmit" }] }],
    "PreToolUse":  [{ "matcher": "Edit|Write|MultiEdit|NotebookEdit",
                      "hooks": [{ "type": "command", "command": "agentspaces hook claude-code PreToolUse" }] }],
    "PostToolUse": [{ "matcher": "ExitPlanMode|TodoWrite|Read|Edit|Write|MultiEdit|NotebookEdit",
                      "hooks": [{ "type": "command", "command": "agentspaces hook claude-code PostToolUse" }] }],
    "PreCompact":       [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code PreCompact" }] }],
    "Stop":             [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code Stop" }] }],
    "SessionEnd":       [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code SessionEnd" }] }]
  }
}
```

Claude Code versions with task hooks can also share task-list steps: add `TaskCreated` and
`TaskCompleted` entries the same way. The plugin leaves them out, because an older Claude Code refuses a
plugin that names an event it does not know.

## Codex

`agentspaces codex install` writes these hooks into `~/.codex/hooks.json` (or `$CODEX_HOME/hooks.json`),
merged with your own; see [plugins.md](plugins.md). A repository can carry them in `.codex/hooks.json`
instead, which Codex loads once the project is trusted. Either way, Codex asks you to review and trust each
new or changed hook (`/hooks`) before it runs it.

The hooks, as `harness/plugins/codex/hooks/hooks.json` ships them (path from the PWS repo root):

| Event | Matcher | What it does |
|---|---|---|
| `SessionStart` | `startup\|resume\|clear\|compact` | registers the session; the opening context, with the session's checkpoint after a compaction |
| `UserPromptSubmit` | | the prompt as live activity; the per-prompt AgentSpaces block |
| `PreToolUse` | `apply_patch` | reserves the files the patch touches; their notes and any reservation elsewhere |
| `PostToolUse` | `update_plan\|apply_patch` | the plan as live activity; supported edited files offered to the cache |
| `PreCompact` | | the session's checkpoint |
| `Stop` | | the turn and the checkpoint; holds the session back once to leave a note, and once per `changes` verdict on its work until it requests a review of the fix (prints `{}` otherwise) |
| `SessionEnd` | | retires the session's agent (timeout 3 s, the most Codex allows for this event) |

Codex runs a plugin's hooks only for plugins installed by hand in Codex desktop, which is why the CLI gets
them through `hooks.json`.

## What a hook does when something is wrong

A hook never fails its harness. With no resident, no token, a refused call, or a malformed payload, it
returns the native quiet response and exits 0. Most events return empty output; Antigravity returns native JSON, and Codex Stop returns `{}`. Unknown events return empty output. The whole run is bounded by `AGENTSPACES_HOOK_BUDGET_MS` (2,000 ms by
default). Set `AGENTSPACES_DEBUG=1` to see why a hook printed nothing.

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `AGENTSPACES_URL` | the resident's socket | a resident's loopback API instead, such as `http://127.0.0.1:7470` |
| `AGENTSPACES_TOKEN` | read from the token file | the install token |
| `AGENTSPACES_TOKEN_FILE` | `$AGENTSPACES_HOME/token` | where the token is read |
| `AGENTSPACES_HOME` | `~/.agentspaces` | the resident's home |
| `AGENTSPACES_CAPABILITIES` | none | what the session offers, comma-separated: `review,implement` |
| `AGENTSPACES_REPO` | resolved by the resident from `cwd` | the repository, when the resident cannot see `cwd` |
| `AGENTSPACES_HOOK_BUDGET_MS` | `2000` | the most a hook run may take |
| `AGENTSPACES_LIVE` | shares when the resident's switch is on | `0` suppresses live work reports; lifecycle/checkpoints continue; separate cache/MCP writes remain possible |
| `AGENTSPACES_CACHE` | enabled | `0` skips automatic hook cache requests; resident/repo controls in [live.md](live.md#the-file-cache) govern cache storage |
| `AGENTSPACES_STOP_NOTE` | enabled | `0` disables the native completion reminder where the adapter supports it |
