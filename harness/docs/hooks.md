# Wiring the hooks

Written for: developers who run Claude Code or Codex and want their sessions on an AgentSpaces fleet.

The `agentspaces` command reads the harness's hook payload on stdin and prints what the harness
expects:

- `SessionStart` registers the session with the resident, which makes a fleet agent for it, and prints
  the context package as `hookSpecificOutput.additionalContext`.
- `UserPromptSubmit`, `PreToolUse` (edit tools), `PostToolUse` (plan tools), and `Stop` keep the session
  alive and, with [live working state](live.md) on, share its prompts, edit notes, plans, and turns.
  `UserPromptSubmit` injects what other sessions did since the last prompt, and `PreToolUse` warns
  before an edit to a file another session is editing.
- `SessionEnd` retires the session's agent at once. Without it, the agent retires after `session.ttl`
  (24 hours) with no hook.

Every other event prints nothing, so wiring more events early is harmless. The plugins of
[plugins.md](plugins.md) wire all of these.

Every hook and every MCP call renews the session's presence. A session idle for
`agentspaces.harness.presence.lease` (5 minutes) drops out of other sessions' context until its next
prompt; its agent stays registered until `SessionEnd` or `session.ttl`.

## Claude Code

`~/.claude/settings.json` for every project, or `.claude/settings.json` in one repository:

```json
{
  "hooks": {
    "SessionStart":     [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code SessionStart" }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code UserPromptSubmit" }] }],
    "PreToolUse":  [{ "matcher": "Edit|Write|MultiEdit|NotebookEdit",
                      "hooks": [{ "type": "command", "command": "agentspaces hook claude-code PreToolUse" }] }],
    "PostToolUse": [{ "matcher": "ExitPlanMode|TodoWrite",
                      "hooks": [{ "type": "command", "command": "agentspaces hook claude-code PostToolUse" }] }],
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

The hooks, as `plugins/codex/hooks/hooks.json` ships them:

| Event | Matcher | What it does |
|---|---|---|
| `SessionStart` | `startup\|resume\|clear\|compact` | registers the session; the opening context, with the session's checkpoint after a compaction |
| `UserPromptSubmit` | | the prompt as live activity; the per-prompt AgentSpaces block |
| `PreToolUse` | `apply_patch` | reserves the files the patch touches; their notes and any reservation elsewhere |
| `PostToolUse` | `update_plan` | the plan as live activity |
| `PreCompact` | | the session's checkpoint |
| `Stop` | | the turn and the checkpoint; holds the session back once to leave a note, and once per `changes` verdict on its work until it requests a review of the fix (prints `{}` otherwise) |
| `SessionEnd` | | retires the session's agent (timeout 3 s, the most Codex allows for this event) |

Codex runs a plugin's hooks only for plugins installed by hand in Codex desktop, which is why the CLI gets
them through `hooks.json`.

## What a hook does when something is wrong

A hook never fails its harness. With no resident, no token, a refused call, or a malformed payload, it
prints nothing and exits 0. The whole run is bounded by `AGENTSPACES_HOOK_BUDGET_MS` (2,000 ms by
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
| `AGENTSPACES_LIVE` | shares when the resident's switch is on | `0` keeps this session's work to itself; hooks send heartbeats only |
