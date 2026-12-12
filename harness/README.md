# AgentSpaces Harness

AgentSpaces for AI coding harnesses: one Rust binary, `agentspaces`, that Claude Code and Codex hooks
call, that runs as your resident fleet member, and that writes the harness records (notes, tasks,
presence, checkpoints) the fleet's peers share. For developers who run several coding agents and want
them to see each other's work: sessions on the fleet, the context package, shared memory through an MCP
server and plugins for Claude Code and Codex, and, once you run `agentspaces live on`, each session's
plans, turn results, prompts, and edit notes shared while it works. It needs no Java or Node, and it
joins your personal workspace ([agentspaces-pws](https://github.com/badmonkeyai/agentspaces-pws)) when
one runs.

## Quick start: two harnesses see each other

Put the `agentspaces` command on your `PATH`. From a clone with
[agentspaces-rust](https://github.com/badmonkeyai/agentspaces-rust) checked out beside it:

```sh
cargo install --path rust     # the agentspaces command
agentspaces resident &        # optional: the first hook starts it anyway
agentspaces status            # resident unix:~/.agentspaces/resident.sock, its group, its sessions
```

Install the Claude Code plugin (hooks, the MCP server, and the memory skill), and wire Codex as
[docs/plugins.md](docs/plugins.md) says:

```sh
claude plugin marketplace add badmonkeyai/agentspaces-pws   # or the clone's root directory
claude plugin install agentspaces@agentspaces
```

Or wire only the hooks, in Claude Code (`~/.claude/settings.json`) and Codex (`~/.codex/hooks.json`):

```json
{
  "hooks": {
    "SessionStart": [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code SessionStart" }] }],
    "SessionEnd":   [{ "hooks": [{ "type": "command", "command": "agentspaces hook claude-code SessionEnd" }] }]
  }
}
```

For Codex, use the same file shape with `codex` in place of `claude-code`. Start a Claude Code session,
then a Codex session in the same repository: the Codex session's first context names the Claude Code one. [docs/hooks.md](docs/hooks.md) has both
files in full, trust prompts included.

## What it is

- `agentspaces resident`: your fleet member, with the harness API on a 0600 Unix socket and on loopback.
- One subordinate fleet agent per harness session, with its own card and a signed presence entry.
- The hook adapters and the stdio MCP bridge, which speak only the resident's API, never the wire.
- Coordination through the group's spaces: tasks, artifacts, reservations, notes, and live working state.
- `agentspaces-harness-records`, with golden vectors that every other implementation must match.

## Add it to your build

The records, for a Java peer that reads or writes harness entries:

```xml
<dependency>
  <groupId>ai.badmonkey.agentspaces</groupId>
  <artifactId>agentspaces-harness-records</artifactId>
  <version>0.7.0</version>
</dependency>
```

`vectors/harness-golden.json` pins every record's bytes for implementations in other languages.
Nothing here is published yet. [docs/README.md](docs/README.md)
lists the documents.

## Where to read next

- [grok/README.md](grok/README.md): first-party Grok native hooks, owned setup and model-requested fleet context; live-client acceptance pending.
- [antigravity/README.md](antigravity/README.md): native Antigravity plugin, setup and current live-validation limits.

- [docs/plugins.md](docs/plugins.md): the Claude Code and Codex plugins, the MCP tools, and attribution.
- [docs/hooks.md](docs/hooks.md): wiring the hooks into Claude Code and Codex, and what each hook does.
- [docs/live.md](docs/live.md): sharing sessions' work while it happens, and opting out.
- [examples/cross-harness-memory](examples/cross-harness-memory/README.md): a Codex note read in Claude Code.
- [docs/resident.md](docs/resident.md): the resident, which group it joins, its files, settings, and API.
- [docs/agentspaces-harness.md](docs/agentspaces-harness.md): the design, the decisions the code cites, and the build record.

## License

The harness is part of [agentspaces-pws](../README.md), under its Apache License 2.0: see
[LICENSE](../LICENSE) and [NOTICE](../NOTICE). Contributions are welcome: see
[CONTRIBUTING.md](../CONTRIBUTING.md), the [code of conduct](../CODE_OF_CONDUCT.md),
[SECURITY.md](../SECURITY.md) for reporting a vulnerability, and [CHANGELOG.md](../CHANGELOG.md).
