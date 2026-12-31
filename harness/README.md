# AgentSpaces Harness

One Rust command, `agentspaces`, connects Claude Code, Codex, Antigravity CLI and first-party Grok Build to
an AgentSpaces fleet. Hooks establish presence and checkpoints; MCP tools and four coordination skills
share tasks, notes, reservations, artifacts and reviews. Each client has its own context and completion
behavior, described in the [four-harness setup guide](docs/plugins.md).

The harness lives inside [agentspaces-pws](../README.md). Its binary needs no Java or Node runtime and
joins a running PWS, a configured fleet, or a group of its own. Live activity and the separate file cache
have independent [sharing controls](docs/live.md).

## Quick start: connect your coding client

Run from the **agentspaces-pws repository root**, with
[agentspaces-rust](https://github.com/badmonkeyai/agentspaces-rust) checked out beside that repository:

```sh
cargo install --locked --path harness/rust
agentspaces status             # the first hook or MCP call from a client can start the resident
```

Choose the install path for your client. The Claude Code marketplace is at the repository root, outside `harness/`:

| Client | Setup | Full guide |
|---|---|---|
| Claude Code | `claude plugin marketplace add badmonkeyai/agentspaces-pws`, then `claude plugin install agentspaces@agentspaces` | [Claude Code](docs/plugins.md#claude-code) |
| Codex CLI | `agentspaces codex install` and trust `/hooks` | [Codex CLI and desktop](docs/plugins.md#codex) |
| Antigravity CLI | `agentspaces antigravity install` | [Antigravity](antigravity/README.md) |
| First-party Grok CLI | Resolve imported-plugin conflicts, then `agentspaces grok install` | [Grok](grok/README.md) |

The three `agentspaces` installers each offer `--dry-run`, `status` and `uninstall`. The Codex and Antigravity
installers write the binary's full path into the MCP config and the hooks, because a client started from the Dock
or an editor may run with a PATH that leaves out `~/.cargo/bin`. Set `AGENTSPACES_BIN` to write another path, and
install again after you move the binary. After installing, start
a new client session, check that its hooks and MCP tools are enabled, and ask it for the fleet context. We
captured the native hook payloads from `agy` 1.5.30 and `grok` 2.0.15, and each native guide lists the live
checks that remain. After you change the binary, [restart the resident](docs/resident.md#upgrading-the-resident)
if an older one is still running.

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
  <version>0.8.0</version>
</dependency>
```

`vectors/harness-golden.json` pins every record's bytes for implementations in other languages.
Build and publication prerequisites are in [CONTRIBUTING.md](../CONTRIBUTING.md). [docs/README.md](docs/README.md)
lists the documents.

## Where to read next

- [The Personal Workspace guide](https://badmonkey.ai/agentspaces/pws-guide.html#claude): connect Claude Code and the other harnesses to your PWS, step by step.
- [README-skills.md](../README-skills.md): the product overview, harness by harness, with the skills and the PWS integration.
- [grok/README.md](grok/README.md): first-party Grok native hooks, owned setup and model-requested fleet context; live-client acceptance pending.
- [antigravity/README.md](antigravity/README.md): native Antigravity plugin, setup and current live-validation limits.
- [docs/skills.md](docs/skills.md): what each harness tells its agent, what goes in each space, and the companion block for your project's instruction file; each harness folder has a `SKILLS.md`.
- [docs/plugins.md](docs/plugins.md): all four integrations, verification, removal, MCP tools and attribution.
- [docs/hooks.md](docs/hooks.md): the lifecycle differences and manual hook wiring.
- [docs/live.md](docs/live.md): sharing sessions' work while it happens, and opting out.
- [examples/cross-harness-memory](examples/cross-harness-memory/README.md): a Codex note read in Claude Code.
- [docs/resident.md](docs/resident.md): the resident, which group it joins, its files, settings, and API.
- [docs/agentspaces-harness.md](docs/agentspaces-harness.md): the design, the decisions the code cites, and the build record.

## License

The harness is part of [agentspaces-pws](../README.md), under its Apache License 2.0: see
[LICENSE](../LICENSE) and [NOTICE](../NOTICE). Contributions are welcome: see
[CONTRIBUTING.md](../CONTRIBUTING.md), the [code of conduct](../CODE_OF_CONDUCT.md),
[SECURITY.md](../SECURITY.md) for reporting a vulnerability, and [CHANGELOG.md](../CHANGELOG.md).
