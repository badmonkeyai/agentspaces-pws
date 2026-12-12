#!/usr/bin/env bash
# A note from a Codex session, read with its provenance in a Claude Code session (agentspaces-harness.md
# section 11, phase 1.3). Spends model tokens: one codex exec run and one claude -p run.
set -euo pipefail
cd "$(dirname "$0")"
PLUGIN="$(cd ../../plugins/claude-code && pwd)"

command -v agentspaces >/dev/null || { echo "put the agentspaces command on PATH"; exit 1; }
agentspaces status >/dev/null || { echo "start the resident first: agentspaces resident &"; exit 1; }

PROJECT="$(mktemp -d)"
trap 'rm -rf "$PROJECT"' EXIT
git -C "$PROJECT" init -q
git -C "$PROJECT" remote add origin "git@example.org:demo/cross-harness-memory.git"
TITLE="cross-harness demo $(date +%s)"
TEXT="The demo build needs Java 21; Java 17 fails at the records module."

if [ "${CODEX:-run}" = "skip" ]; then
  echo "== codex (skipped): writing the note as a Codex session would"
  (cd "$PROJECT" && agentspaces note put --harness codex --title "$TITLE" --text "$TEXT" >/dev/null)
else
  echo "== codex: sharing a note through the agentspaces MCP server"
  codex exec --json --sandbox read-only -C "$PROJECT" \
    -c 'mcp_servers.agentspaces.command="agentspaces"' \
    -c "mcp_servers.agentspaces.args=[\"mcp\",\"--harness\",\"codex\",\"--project\",\"$PROJECT\"]" \
    "Call the agentspaces space_put tool once, with title \"$TITLE\" and text \"$TEXT\". Then stop." \
    > "$PROJECT/codex.jsonl"
fi

echo "== claude code: finding it, with the AgentSpaces plugin"
(cd "$PROJECT" && claude -p --plugin-dir "$PLUGIN" \
  --allowedTools "mcp__plugin_agentspaces_agentspaces__space_search" \
  "Use the space_search tool to find the note titled \"$TITLE\". Reply with its title and text, the harness and agent that wrote it, and when.")

echo "== the fleet's record of it"
agentspaces note search "$TITLE" --limit 1 | grep -E '"(title|harness|agent|attestation)"'
