# Wiring the hooks

Written for: developers wiring Claude Code, Codex, Antigravity CLI or Grok Build CLI into AgentSpaces.

Use the [four-harness installation guide](plugins.md) for normal setup. The examples below are manual alternatives to plugin/setup activation; do not enable both copies. `agentspaces hook <harness> <event>` reads a native JSON payload on stdin and returns that client's response shape.

## How the clients differ

| Client | How context reaches the model | Session end and compaction | Before the session stops |
|---|---|---|---|
| Claude Code | `additionalContext` when the session opens, with each prompt, and before each edit. | `SessionEnd` retires the session. `PreCompact` writes a checkpoint. | The Stop hook holds the session back after edits it has not reported, or while a review of its changes is unresolved. |
| Codex | Context when the session opens, with each prompt, and before each edit. | `SessionEnd` retires the session. `PreCompact` writes a checkpoint. | Codex turns the Stop hook's block into a prompt to continue. |
| Antigravity | `injectSteps` when the session starts and on each model call, and a reason before each edit. | Antigravity has no `SessionEnd` or `PreCompact` hook. Presence expires with its lease, and Stop writes a checkpoint. | The plugin asks the model to continue only after a normal idle finish. It never does so after a cancellation or an error, or while a continuation is already active. |
| Grok 2.0.15 | `additionalContext` before each edit. The rule asks the model to call the MCP tool `session_context` when a task starts or resumes. | `SessionEnd` retires the session. `PreCompact` writes a checkpoint. | The native Stop hook holds the session back. After a failure or a cancellation, the hook only writes a checkpoint. It ignores the Stop that Grok fires at shutdown. |

Grok does not pass the output of `SessionStart` or `UserPromptSubmit` to the model. Antigravity's six
events and Grok's twelve events have their own payload keys and their own handlers. If you copy the
`claude-code` command strings for them, the sessions get the wrong label. The
[Antigravity](../antigravity/README.md) and [Grok](../grok/README.md) guides show the native configuration
we ship and the captured payloads behind it.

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
| `AGENTSPACES_LIVE` | shares when the resident's switch is on | `0` stops the live reports of prompts, turns, plans and edits. Session registration, heartbeats and checkpoints carry on, and the file cache and the model's own MCP writes still work |
| `AGENTSPACES_CACHE` | enabled | `0` stops the hooks from asking the resident to cache files. The resident's and the repository's controls in [live.md](live.md#the-file-cache) decide what the cache stores |
| `AGENTSPACES_STOP_NOTE` | enabled | `0` disables the native completion reminder where the adapter supports it |
