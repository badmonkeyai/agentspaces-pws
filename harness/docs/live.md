# Live working state

Written for: developers who want their Claude Code and Codex sessions to see each other's work while
it happens.

Once you turn it on, every session on your resident shares its intermediate output with the fleet: what
it plans, what each turn concluded, what it was asked, and which files it is editing. Other sessions,
on your machine or on teammates' residents in the same group, see it:

- **at session start**, in the opening context, under "Live sessions in this repository";
- **on every prompt**, as a digest of what the other sessions planned, concluded, were asked, and
  started editing since your last prompt;
- **before an edit**, as a warning when another session is editing the same file;
- **through MCP**, with the `live_sessions` and `live_activity` tools and the `agentspaces://live`
  resources.

## Turn it on

It is off until you run, once:

```sh
agentspaces live on        # agentspaces live off, agentspaces live status
```

The resident keeps the choice in `$AGENTSPACES_HOME/live.json`. Two opt-outs narrow it:

- **A repository**: commit `.agentspaces/live.json` with `{"share": false}` to share nothing, or
  `{"share": ["plan", "edit"]}` to share only those kinds.
- **A session**: start the harness with `AGENTSPACES_LIVE=0`. Its hooks then send heartbeats only, and
  nothing about its work leaves the process.

## What is shared

| Kind | From Claude Code | From Codex |
|---|---|---|
| `plan` | the approved plan (`ExitPlanMode`), the to-do list (`TodoWrite`), and task steps (`TaskCreated`, `TaskCompleted`) | `update_plan` |
| `turn` | `last_assistant_message` at `Stop` | `last_assistant_message` at `Stop` |
| `prompt` | the prompt at `UserPromptSubmit` | the prompt at `UserPromptSubmit` |
| `edit` | a note that a file is being edited, from `Edit`, `Write`, `MultiEdit`, `NotebookEdit`, before they run | the files an `apply_patch` adds, updates, deletes, or moves, before it runs |

- An edit note names the file, relative to the repository, and a summary such as `edit +2/-1`. It never
  holds the file's content. It stays while the session keeps editing, and lapses 30 minutes after the
  last edit.
- Each session has one current plan. Turns and prompts stay for 24 hours.
- Every text passes the same secret redaction as notes. Each entry is signed by the session's own
  agent, so readers see which harness, session, and machine it came from.
- On a shared group, give the group a content key (its `content-key` in the fleet file), so relays and
  members without the key cannot read what sessions share.

Codex's `Stop` hook must print JSON, so the CLI always prints `{}` for it, even when the resident is down.
