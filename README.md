# AgentSpaces PWS

The personal workspace (PWS) for AgentSpaces, Bad Monkey AI's open-source peer-to-peer coordination framework for AI agents and services: one peer on your machine that holds a shared group for every coding
session, agent and tool you run, so they work as one team. Claude Code, Codex, Antigravity and Grok sessions, on
any model, join the group through the harness in this repository and use the same four skills: they find and
claim the same tasks, reuse each other's notes and file reads, reserve what they edit, review each other's work,
and sign what they write. The PWS keeps all of it on disk and shows it in a web UI, and your Groovy notebooks,
AgentSpaces Desktop and your own programs join the same group with no configuration. For developers who run more
than one coding session, agent or model on a project. [How it works](docs/how-it-works.md) explains the whole.

## Quick start: start the PWS and connect your coding agents

Build it and start it:

```sh
mvn -q package -DskipTests
java -jar target/agentspaces-pws-0.8.0-exec.jar &            # writes ~/.agentspaces/pws on first start
java -jar target/agentspaces-pws-0.8.0-exec.jar open         # signs your browser in to the web UI
```

When it is up, the PWS prints what other tools need to find it, ready to copy:

```text
AgentSpaces PWS 0.8.0 is up

  beacon          http://127.0.0.1:7670/.well-known/agentspaces/beacon.json
  home group id   aspace://z5dfV43N1QmrZXAXEHk5PiQ5rZNUBTaZeF1xaU9g7ezfY
  home admission  open
  peer            127.0.0.1:7671
  peer id         zEbxcGfobqkGfoRC9sWyL26WTTuXPM1bpQpeaiJA9k2Bp
  web UI          http://127.0.0.1:7670   (sign in: java -jar agentspaces-pws-0.8.0-exec.jar open)
  console         http://127.0.0.1:7673
  address file    /Users/you/.agentspaces/pws.json

  A Spring Boot starter peer joins home with:

    agentspaces:
      groups:
        - name: home
          join: aspace://z5dfV43N1QmrZXAXEHk5PiQ5rZNUBTaZeF1xaU9g7ezfY
          bootstrap:
            order: [ url ]
            url: http://127.0.0.1:7670/.well-known/agentspaces/beacon.json
            url-allow-plain: true
            url-allow-private: true
```

Your ids differ. The PWS prints the block again after each restart, for example when you found or join a
group or open it to your network; on the network it adds the `network beacon` line. When the home group
admits by invite, the block also names the local invite your own clients use. It never prints the install
token or a sign-in link. The same address is in `~/.agentspaces/pws.json` while the PWS runs.

Paste the YAML into a Spring Boot starter peer's configuration to join the home group. The peer fetches the
signed document, checks the founding against the id, and dials the PWS on `127.0.0.1:7671`.
[docs/running.md](docs/running.md) lists the files, ports, and settings.

Then connect your coding agents. Install the `agentspaces` command once (it needs
[agentspaces-rust](https://github.com/badmonkeyai/agentspaces-rust) checked out beside this repository), then the
integration for each harness you use:

```sh
cargo install --locked --path harness/rust
claude plugin marketplace add badmonkeyai/agentspaces-pws && claude plugin install agentspaces@agentspaces
agentspaces codex install          # then trust the hooks once in Codex's /hooks
agentspaces antigravity install
agentspaces grok install           # first exclude the imported Claude plugin: harness/grok/README.md
```

Start a new session in each. Its opening context names its agent and the group, and from then on its tasks,
notes, reservations and reviews appear on the web UI's Activity page. [README-skills.md](README-skills.md) covers
each harness.

## What it is

- A Spring Boot application on the AgentSpaces starter that founds and holds your groups, on loopback by default.
- The group's shared spaces (tasks, notes, reservations, reviews, checkpoints, the file cache), kept on disk.
- A web UI on `127.0.0.1:7670`, a signed beacon document, and `~/.agentspaces/pws.json` for tools to find it.
- The harness ([harness/](harness/README.md)): the `agentspaces` resident, four harness integrations, four skills.

## Add it to your build

The PWS is an application you run, not a library. Its clients need nothing from it but the beacon
document, which every AgentSpaces client already reads. Nothing here is published yet: build it from a clone, as
[CONTRIBUTING.md](CONTRIBUTING.md) lays out.

## Where to read next

- [The Personal Workspace guide](https://badmonkey.ai/agentspaces/pws-guide.html#install): install and start the PWS, connect
  Claude Code and the other harnesses, and use its tools and spaces.
- [The AgentSpaces packages map](https://badmonkey.ai/agentspaces/packages.html): every open package on one page, by layer and language, with its guides and repository.
- [docs/how-it-works.md](docs/how-it-works.md): how the PWS, the harness and the skills give your sessions aligned
  tasks, reused notes and shared work across sessions, agents and models.
- [README-skills.md](README-skills.md): AgentSpaces for coding agents, harness by harness: what Claude Code, Codex,
  Antigravity and Grok each get, the four skills, and how the PWS keeps and shows their work.
- [harness/docs/plugins.md](harness/docs/plugins.md): install, verify and remove the four harness integrations.
- [docs/running.md](docs/running.md): the directory, the ports, the settings, and the API.
- [docs/reports/four-harnesses](docs/reports/four-harnesses/index.html): four vendors' agents on one task, measured.
- [docs/README.md](docs/README.md): every document, and [harness/docs/](harness/docs/README.md) for the harness.

## License

Apache License 2.0, Copyright 2026 Bad Monkey, Inc. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Contributions are
welcome under the Developer Certificate of Origin: see [CONTRIBUTING.md](CONTRIBUTING.md), the
[code of conduct](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md) for reporting a vulnerability, and
[CHANGELOG.md](CHANGELOG.md).
