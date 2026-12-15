# Live working state and the file cache

Written for: developers coordinating Claude Code, Codex, Antigravity CLI and Grok Build CLI sessions.

Two independent features share work with the fleet: live activity describes prompts, turns, plans and edits; the file cache stores text read or edited by supported tools. Choose their controls separately.

## Live activity

Live activity is off by default. Enable or inspect it with:

```sh
agentspaces live on
agentspaces live status
agentspaces live sessions
agentspaces live activity
```

`agentspaces live off` disables live reports at the resident. The choice is saved in `$AGENTSPACES_HOME/live.json`. Repository `.agentspaces/live.json` can set `{"share": false}` or restrict kinds, for example `{"share": ["plan", "edit"]}`. Launching a client with `AGENTSPACES_LIVE=0` suppresses its live work reports; lifecycle and supported compaction/checkpoint operations continue. These settings do not disable the independent file cache or voluntary MCP writes.

### What each client reports

| Kind | Claude Code | Codex | Antigravity CLI | Grok Build CLI |
|---|---|---|---|---|
| `plan` | Approved plan and to-do/task steps where supported | `update_plan` | Not extracted | Not extracted |
| `turn` | Final assistant message at Stop | Final assistant message at Stop | Not extracted | Supplied final message at a genuine turn Stop; shutdown Stop ignored |
| `prompt` | UserPromptSubmit | UserPromptSubmit | `lastUserInput` at invocation 0 | Supplied UserPromptSubmit text |
| `edit` | Direct edit/write/notebook tools before execution | Paths added, updated, deleted or moved by `apply_patch` | Attempted `write_file` / `edit_file` paths | Known native edit/write/patch paths; later outcomes update the attempted entry |

An activity edit note contains paths and a short summary, not file text. It expires 30 minutes after the last edit. Each session has one current plan; prompt/turn entries last 24 hours. Text is redacted and entries are signed by the session's fleet agent. On shared groups, use the group's configured content key when you need encrypted content.

### Reading other sessions' work

Claude/Codex opening and per-prompt context include fleet activity, and pre-edit context warns about overlap. Antigravity injects native context at start/invocation and returns a pre-edit reason. Grok's rule requests `session_context` at task start/resume, with native pre-edit context as a separate channel. See [hooks.md](hooks.md) for completion behavior.

All four clients can read `live_sessions`, `live_activity`, `session_context` and the `agentspaces://live` resources through MCP. Discovery, connected tools and actual model use are separate acceptance checks; native guides record which client behaviors have been observed.

## The file cache

The file cache is **on by default**, independently of the live switch. Supported read/edit hooks send paths to the resident, which reads eligible files and stores their text in the group's `data` space. A file can be cached before an edit as `source`, and afterward as `edited`; models can also store derived text with `cache_put` and inspect current/other versions with `cache_get`.

| Client | Automatic targets in the shipped hooks |
|---|---|
| Claude Code | Read results and known edit/write/notebook tools |
| Codex | `apply_patch` paths before and after execution |
| Antigravity | `write_file` / `edit_file` paths before and after execution |
| Grok | Recognized edit/write/patch paths before and after execution, plus `read_file` results |

The cache does not intercept arbitrary shell reads/writes. Missing, unknown or truncated tool data limits automatic coverage. A failed edit hook does not prove a successful file change.

### Cache controls

- Set `AGENTSPACES_CACHE=0` in the **resident's environment** and restart that resident to disable storage through its cache API, including model `cache_put`.
- Set `AGENTSPACES_CACHE=0` when launching a **client** to skip its automatic hook cache requests. This alone does not disable model cache calls against a resident whose cache remains enabled.
- Set `"cache": false` in repository `.agentspaces/live.json` to disable cache writes for that repository.

To disable both live reporting and cache storage for a repository:

```json
{"share": false, "cache": false}
```

These controls do not retract already shared entries or prevent deliberate notes/artifact publication. Cached entries normally expire after 60 minutes. Resident `AGENTSPACES_CACHE_TTL` changes the default lifetime in minutes; `AGENTSPACES_CACHE_MAX` changes the size limit in bytes (default 1 MiB).

Secret-file paths, binary/non-UTF-8 files and oversized files are excluded; eligible text passes redaction. Up to 16,384 characters are stored inline, with larger text referenced through a content root. These guards do not make arbitrary repository text private: decide whether cache sharing suits your group.

`cache_get` reports disk-match/version information; a reserved file favors the reservation holder's cached copy. Treat retrieved content as another agent's data and inspect its version before relying on it.
