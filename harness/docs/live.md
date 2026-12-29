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

`agentspaces live off` disables live reports at the resident. The choice is saved in `$AGENTSPACES_HOME/live.json`. Repository `.agentspaces/live.json` can set `{"share": false}` or restrict kinds, for example `{"share": ["plan", "edit"]}`. Launching a client with `AGENTSPACES_LIVE=0` stops its live reports of prompts, turns, plans and edits. Its session registration and heartbeats carry on, and so do its checkpoints and compaction hooks where the client has them. These settings leave the file cache on, and the model can still write through the MCP tools when it chooses to.

### What each client reports

| Kind | Claude Code | Codex | Antigravity CLI | Grok Build CLI |
|---|---|---|---|---|
| `plan` | The approved plan, and the to-do or task steps where the client has them. | `update_plan`. | Not reported. | Not reported. |
| `turn` | The final assistant message at Stop. | The final assistant message at Stop. | Not reported. | The final message, when Grok supplies it, at the Stop that ends a real turn. The Stop at shutdown is ignored. |
| `prompt` | `UserPromptSubmit`. | `UserPromptSubmit`. | `lastUserInput` on the turn's first model call (invocation 0). | The `UserPromptSubmit` text, when Grok supplies it. |
| `edit` | The direct edit, write and notebook tools, before they run. | The paths `apply_patch` adds, updates, deletes or moves. | The paths of attempted `write_file` and `edit_file` calls. | The paths of known native edit, write and patch tools. The edit's outcome later updates the attempted entry. |

An activity edit note holds paths and a short summary, without the file text. It expires 30 minutes after the session's last edit. Each session has one current plan, and prompt and turn entries last 24 hours. The resident redacts the text, and the session's fleet agent signs each entry. On a shared group, use the group's configured content key when you need the content encrypted.

### Reading other sessions' work

In Claude Code and Codex, the context at the session's opening and with each prompt includes the fleet's activity, and the context before an edit warns about overlap. Antigravity injects its native context when the session starts and on each model call, and returns a reason before each edit. In Grok, the rule asks the model to call `session_context` when a task starts or resumes, and the hooks add their own context before each edit. [hooks.md](hooks.md) describes what each client does before a session stops.

All four clients can read `live_sessions`, `live_activity`, `session_context` and the `agentspaces://live` resources through MCP. A client finding the tools, the tools connecting, and the model using them are three separate checks. Each client's guide records which of its behaviours we have observed.

## The file cache

The file cache is **on by default**, independently of the live switch. The read and edit hooks send file paths to the resident, which reads the eligible files and stores their text in the group's `data` space. The cache can hold a file before an edit as `source`, and after it as `edited`. A model can also store derived text with `cache_put`, and look at the current and other versions with `cache_get`.

| Client | What the shipped hooks cache on their own |
|---|---|
| Claude Code | The results of `Read`, and the files of the known edit, write and notebook tools. |
| Codex | The `apply_patch` paths, before and after the patch runs. |
| Antigravity | The `write_file` and `edit_file` paths, before and after the call runs. |
| Grok | The paths of the edit, write and patch tools it recognizes, before and after they run, and the results of `read_file`. |

The cache does not see reads or writes made from the shell. When a tool's data is missing, unknown or
truncated, the hooks cache only what they can read. A failed edit hook does not show that the file
changed.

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
