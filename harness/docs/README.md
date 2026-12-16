# Documents

Written for: anyone looking for a document in this repository.

| Document | Written for | What it holds |
|---|---|---|
| [skills.md](skills.md) | developers setting up a harness on a project, and maintainers of what agents are told | The instructions each harness gives its agent, the four skills, what goes in each space, and the companion block for a project's own instruction file |
| [plugins.md](plugins.md) | developers using any of the four harnesses | Install, verify, update and remove Claude Code, Codex, Antigravity and Grok; MCP tools and attribution |
| [hooks.md](hooks.md) | developers wiring a harness | Lifecycle/output differences for all four clients and manual Claude/Codex wiring |
| [live.md](live.md) | developers sharing work between sessions | Live activity, the independent file cache, and their controls |
| [resident.md](resident.md) | developers and operators running the `agentspaces` resident | How the resident starts, which group it joins, its files, its settings, and its API routes |
| [agentspaces-harness.md](agentspaces-harness.md) | contributors and design reviewers | The design, its decisions (D1 to D12), the phase plan, and the implementation record (section 14) |

Start with [four-harness setup](plugins.md), or jump to [Claude Code](plugins.md#claude-code),
[Codex](plugins.md#codex), [Antigravity CLI](../antigravity/README.md) or [Grok Build CLI](../grok/README.md).
The marketplace and build commands use the **agentspaces-pws repository root**.
