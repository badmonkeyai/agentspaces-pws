# AgentSpaces PWS

The personal workspace (PWS): one resident AgentSpaces peer on your machine that founds and holds your
groups, serves the beacon document your other tools join through, and tells them where it is. For
developers who run coding sessions, Groovy notebooks, and AgentSpaces Desktop side by side and want them
in one group without editing a configuration file for each. It holds a signed home group, and its
web UI founds, joins, and leaves groups, shares files, opens the PWS to your network, and admits peers
by invite key or by approval.

The repository also holds the harness for coding agents ([harness/](harness/README.md)): the `agentspaces`
resident and the plugins that let Claude Code, Codex, Antigravity, and Grok sessions share tasks, notes,
reviews, and files through the PWS.

## Quick start: start the PWS and join it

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

## What it is

- A Spring Boot application on the AgentSpaces starter, listening on loopback only by default.
- A signed home group founded on first start, and the founding documents of every group it founds.
- A web UI on `127.0.0.1:7670` (groups, spaces, sessions, files, peers, a log) and the console on 7673.
- The beacon document at `/.well-known/agentspaces/beacon.json`, and an API behind an install token.
- `~/.agentspaces/pws.json`, where the harness, the Groovy console, and Desktop look for it.

## Add it to your build

The PWS is an application you run, not a library. Its clients need nothing from it but the beacon
document, which every AgentSpaces client already reads. Nothing here is published yet: build it from a clone, as
[CONTRIBUTING.md](CONTRIBUTING.md) lays out.

## Where to read next

- [README-skills.md](README-skills.md): AgentSpaces for coding agents, harness by harness: what Claude Code, Codex,
  Antigravity and Grok each get, the four skills, and how the PWS keeps and shows their work.
- [harness/docs/plugins.md](harness/docs/plugins.md): install, verify and remove all four coding-harness integrations.

- [docs/running.md](docs/running.md): the directory, the ports, the settings, and the API.
- [docs/agentspaces-pws.md](docs/agentspaces-pws.md): the design, its decisions, and the build record.
- [harness/README.md](harness/README.md): the harness for coding agents, and its docs in
  [harness/docs/](harness/docs/README.md).

## License

Apache License 2.0, Copyright 2026 Bad Monkey, Inc. See [LICENSE](LICENSE) and [NOTICE](NOTICE). Contributions are
welcome under the Developer Certificate of Origin: see [CONTRIBUTING.md](CONTRIBUTING.md), the
[code of conduct](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md) for reporting a vulnerability, and
[CHANGELOG.md](CHANGELOG.md).
