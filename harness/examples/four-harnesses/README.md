# Four harnesses, one task

Written for: anyone who wants to rerun the four-harness report, or check the script before trusting the report.

Claude Code, Codex, Antigravity and Grok finish one feature together in a scratch repository, coordinating only
through an AgentSpaces group. [`run.mjs`](run.mjs) drives them; [`shoot.mjs`](shoot.mjs) takes the screenshots of the
PWS UI. The report is [docs/reports/four-harnesses/](../../../docs/reports/four-harnesses/README.md).

```sh
node run.mjs --dry      # no model: each role makes the same coordination moves through `agentspaces mcp`
node run.mjs            # the real run: about ten CLI sessions on four accounts
node run.mjs --keep     # leave the demo PWS running afterwards, to browse http://127.0.0.1:17670
```

## What it needs

- `agentspaces` on the PATH, and a PWS build in `../../../target` (`./verify.sh` at the repository root makes both).
- `claude`, `codex`, `agy` and `grok`, each signed in, with the AgentSpaces plugin installed for each:
  the Claude Code plugin from this repository's marketplace, `agentspaces codex install` (then trust the hooks in
  Codex's `/hooks`), `agentspaces antigravity install`, and `agentspaces grok install`.
- Node 22 or newer, Python 3, git, and Google Chrome for the screenshots.

## Isolation

The run never touches your own PWS, resident or sessions. It starts a throwaway PWS on ports 17670 to 17673 with its
own directory and address file, and a resident with its own home, under `--dir` (default `$TMPDIR/four-harnesses`).
Each CLI keeps its own sign-in; only these point it at the demo:

| Harness | How it reaches the demo |
|---|---|
| Claude Code | `AGENTSPACES_HOME`, `AGENTSPACES_PWS`, `AGENTSPACES_RESIDENT_PORT=off`, `AGENTSPACES_AUTOSTART=0` |
| Codex | the same, and `-c mcp_servers.agentspaces.env_vars=[...]`: Codex passes an MCP server only the variables it names |
| Antigravity | the same, and `--settings` with the allow rules `mcp(*)`, `write_file(<repo>)`, `edit_file(<repo>)`, `run_command(python3 -m unittest)` |
| Grok | the same, and a project `.grok/config.toml` that gives its AgentSpaces MCP server those variables, read because `GROK_FOLDER_TRUST=0` lifts the folder-trust gate for the run |

Permissions stay narrow: edits inside the scratch repository, `python3 -m unittest` and `python3 -m slugkit`, and
the AgentSpaces tools. No CLI runs with its skip-all-permissions flag.

## What it records

`<dir>/record.json`: each role's start, end and exit; the moments (the plan, Grok's claim, the kill, the lapse, the
takeover, the reviews, the close) with their times; snapshots of the group from the PWS API after each phase; the
outcome the script checks itself (the tests, the command line, the diff, the tasks and reviews); the data cache's
entries by kind and harness; and `agentspaces usage`. `<dir>/logs/` holds each CLI's output, `<dir>/shots/` the
screenshots, with the machine's name replaced by "workstation".
