# Grok hook fixtures

Written for: contributors changing the Grok adapter.

Hook payloads captured from the Grok CLI (`grok` 2.0.15) on 2026-12-12 with a temporary hook file that saved
each event's stdin. Session, prompt and tool-call ids, the home directory and the workspace path were replaced
with neutral values; everything else is as the client sent it. `PreToolUse.json` and `PostToolUse.json` are
Grok's edit tool (`search_replace`); the `-write` files are its write tool. `Stop-shutdown.json` is the `Stop`
Grok fires at session end beside `SessionEnd`, which is not a turn. `src/lib.rs` tests normalize every file.
