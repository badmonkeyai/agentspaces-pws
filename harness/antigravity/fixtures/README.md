# Antigravity hook fixtures

Written for: contributors changing the Antigravity adapter.

One payload per native hook event, captured from the Antigravity CLI (`agy` 1.5.30) on 2026-12-12 with a
throwaway plugin that saved each hook's stdin. Ids, the home directory, and the workspace path were replaced
with neutral values; everything else is as the client sent it. `src/lib.rs` tests normalize every file.
