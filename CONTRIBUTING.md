# Contributing to AgentSpaces PWS

Thank you for your interest in contributing. AgentSpaces PWS is an Apache 2.0 project from
Bad Monkey, Inc., and everything in this repository stays Apache 2.0.

This repository holds the personal workspace (PWS): a Spring Boot application on the AgentSpaces
starter that founds and holds one developer's groups, serves their beacon document, and gives them a
loopback web UI. The space API, peering, signed founding, and the wire live in the
[AgentSpaces core repository](https://github.com/badmonkeyai/agentspaces). The harness records the
Sessions page reads live in [agentspaces-harness](https://github.com/badmonkeyai/agentspaces-harness).
The design this code cites by requirement ("PWS-N-04") and section ("section 10.5") is
[docs/agentspaces-pws.md](docs/agentspaces-pws.md).

## Before you start

- **Questions and ideas** are welcome as [GitHub issues](https://github.com/badmonkeyai/agentspaces-pws/issues).
- **Security issues** must not be filed as public issues. See [SECURITY.md](SECURITY.md) for private
  reporting.
- **Code of conduct:** by participating you agree to the [code of conduct](CODE_OF_CONDUCT.md).

## The checkout layout

Until the AgentSpaces libraries this version builds against are on Maven Central, the PWS builds
against sibling checkouts, as CI does. Clone them side by side and install them in this order:

```text
workspace/
  agentspaces-test-measure/    the timing-measurement test library the core's tests use
  agentspaces/                 the core and the Spring Boot starter
  agentspaces-bootstrap/       the url locator and its Spring Boot auto-configuration
  agentspaces-beacon/          the beacon document and server
  agentspaces-harness/         the harness records (the records module only)
  agentspaces-pws/             this repository
```

```bash
mvn -f agentspaces-test-measure/pom.xml install -DskipTests
mvn -f agentspaces/pom.xml install -DskipTests
mvn -f agentspaces-bootstrap/pom.xml -pl bootstrap,spring-boot-autoconfigure -am install -DskipTests
mvn -f agentspaces-beacon/pom.xml -pl beacon -am install -DskipTests
mvn -f agentspaces-harness/pom.xml -pl records -am install -DskipTests
```

The build needs Java 21 and Maven, and Node 18 or newer for the docs lint. `agentspaces.version` in
`pom.xml` names the version of the libraries it expects.

## Building and testing

```bash
./verify.sh                  # the whole gate, offline once the Maven cache is warm
MVN_FLAGS= ./verify.sh       # the same, letting Maven go online
node tools/docs-lint.mjs     # the README's shape and the docs index
```

`verify.sh` runs `mvn clean install` with every test, then the docs lint. The tests boot real PWS
instances on loopback in temporary directories, with other peers joining them; they need no network
and no model. `tools/a11y.mjs` checks the web UI against WCAG 2.1 A and AA with axe-core in Chrome; it
needs a running PWS and is not part of the gate, so run it when you change a page
([docs/running.md](docs/running.md#the-web-ui)).

## The rules a change must keep

- **Loopback by default.** The web UI and the API answer only a loopback `Host` header, also when the
  PWS is open to the network. The network listener serves the beacon document, invite documents, and
  join requests, nothing else.
- **Every change needs the token.** A route that reads or changes the PWS's state requires the install
  token or the session cookie, and refuses a foreign `Origin`. The PWS never prints the token or a
  sign-in link.
- **Owner-only files.** Everything under the PWS directory is owner-only, and the PWS refuses to start
  on a readable private key or token.
- **Peer text is text.** What a peer wrote reaches the web UI as text nodes, never as HTML. The UI has
  no build step and loads nothing from outside the jar.
- **No wire of its own.** The PWS uses the beacon document, signed founding, delegated join credentials,
  and the file-share convention as the core and the other clients ship them. A change that needs a new
  entry type or wire field belongs in the core, where the specification, the clients in other
  languages, and the golden vectors move together.
- **A test for each fix.** Add the test that fails without the change.

## Pull requests

- Keep pull requests focused; separate refactoring from behavior changes.
- Every source file carries the Apache 2.0 header.
- Tests accompany changes. They run on loopback, use a temporary PWS directory, and wait on conditions,
  not sleeps.
- Update [docs/running.md](docs/running.md) when you change a file, port, setting, or route, and
  [CHANGELOG.md](CHANGELOG.md) for anything a user would notice.

Open an issue first only when you want to discuss a change before writing it. Otherwise open the pull
request and give the context and motivation in its description. If it fixes an issue, say so in the
description ("Fixes #123"), not in the title.

Please don't submit pull requests:

- with GitHub accounts managed by autonomous AI bots;
- for issues already assigned to someone else;
- for polish-only changes: open an issue or write to `oss [at] badmonkey.ai` instead.

Before you submit, run `./verify.sh`. Any code needs careful review by a human, especially code a
coding agent wrote.

## Developer Certificate of Origin (DCO)

Contributions require a [DCO](https://developercertificate.org/) sign-off: every commit carries a
`Signed-off-by` line matching the commit author, which `git commit -s` adds for you. Signing off
certifies that you wrote the change or otherwise have the right to submit it under the Apache 2.0
license. A bot checks this on pull requests.

## Commit messages

A commit message has a short title (under 50 characters if possible) that starts with an uppercase verb,
with no prefix such as `fix:` and no issue or pull request number. Wrap the description at about 72
characters, and link issues after it (`Closes #123`, or `See #123` to reference one without closing
it). End with the `Signed-off-by` trailer:

```text
Add a revoke action to the Access page

The Access page listed approved join requests but could not take one
back. It now calls the revoke route, which evicts the peer.

Fixes #123

Signed-off-by: Firstname Lastname <username@users.noreply.github.com>
```

## Source code style

Java follows the [Spring Framework code style](https://github.com/spring-projects/spring-framework/wiki/Code-Style).
The build runs no formatter; match the code around your change. JavaScript in the web UI is plain ES
modules with no framework and no dependency.
