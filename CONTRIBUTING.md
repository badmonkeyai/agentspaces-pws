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
  agentspaces-rust/            the Rust crates the harness's agentspaces binary builds on (path dependencies)
  agentspaces-pws/             this repository; the harness is its harness/ folder
```

```bash
mvn -f agentspaces-test-measure/pom.xml install -DskipTests
mvn -f agentspaces/pom.xml install -DskipTests
mvn -f agentspaces-bootstrap/pom.xml -pl bootstrap,spring-boot-autoconfigure -am install -DskipTests
mvn -f agentspaces-beacon/pom.xml -pl beacon -am install -DskipTests
```

The harness's records, which the PWS reads, build in this repository: `verify.sh` runs the harness's gate
first, and it installs them. The build needs Java 21 and Maven, Rust 1.99 or newer for the harness's
`agentspaces` binary, and Node 18 or newer for the docs lint. `agentspaces.version` in `pom.xml` names the
version of the libraries it expects.

## Building and testing

```bash
./verify.sh                            # the whole gate, offline once the caches are warm
MVN_FLAGS= CARGO_FLAGS= ./verify.sh    # the same, letting Maven and Cargo go online
./harness/verify.sh                    # the harness's gate alone
node tools/docs-lint.mjs               # the README's shape and the docs index
node tools/docs-lint.mjs harness       # the same for harness/
```

`verify.sh` runs the harness's gate (`harness/verify.sh`), then `mvn clean install` with every test,
then the docs lint. The harness's gate builds and tests its Rust binaries (`harness/rust`, and the Grok
and Antigravity components), with a fake daemon and a real resident on loopback; runs its Maven reactor
(the records with their golden vectors, and the end-to-end module, which runs that binary, or the one
`AGENTSPACES_CLI` names, as a resident with its hooks beside a Java peer); runs `claude plugin validate`
when `claude` is on the `PATH`; and lints its docs. Its tests spend no model tokens. The script in
`harness/examples/cross-harness-memory` drives real harnesses and does spend tokens; it is not part of
the gate. The PWS's tests boot real PWS
instances on loopback in temporary directories, with other peers joining them; they need no network
and no model. `tools/a11y.mjs` checks the web UI against WCAG 2.1 A and AA with axe-core in Chrome; it
needs a running PWS and is not part of the gate, so run it when you change a page
([docs/running.md](docs/running.md#the-web-ui)).

## Releasing the harness binary

Set `version` in `harness/rust/Cargo.toml`, commit, and push a tag `v<version>`. The `release` workflow
builds `agentspaces` for macOS (arm64, x86_64) and Linux (x86_64, arm64), runs the Rust tests on each, and
publishes a GitHub release with the archives, `SHA256SUMS`, and `agentspaces.rb`: the Homebrew formula
from `harness/packaging/homebrew`, filled in with the archives' checksums, ready to copy into a tap. The
formula's `brew services start agentspaces` runs the resident as a service.

## How to change a harness record

- **Do not change the bytes of a version.** A record's fields are part of its bytes, and peers in other
  languages decode the same bytes.
- **Add a version or a record instead,** named `aspace:harness/<Name>@<n>`.
- **Change every implementation in the same pull request.** Each one must encode byte for byte what the
  Java record encodes; its tests read `harness/vectors/harness-golden.json`.
- **Regenerate the vectors only on purpose:** `mvn -f harness/pom.xml -pl records test
  -Dharness.vectors.write=true`, and say why in the pull request.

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
- **Hooks fail open.** A harness hook that cannot reach the resident, or runs past its budget
  (`AGENTSPACES_HOOK_BUDGET_MS`), exits cleanly and lets the harness go on. A Codex `Stop` hook prints `{}`.
- **The harness CLI never speaks the wire.** It talks only to the resident's API.
- **Notes are statements; the data cache holds text.** Live sharing records which file a session edits and how
  many lines, never the text. File text goes only to the data cache (`aspace:harness/Data@1` in the `data` space,
  agentspaces-harness.md D14), through its guards: secret files, binaries and large files are never cached, text is
  redacted first, and `AGENTSPACES_CACHE=0` or a repository's `"cache": false` turns it off.
- **Plugins pass their validators.** `claude plugin validate` for Claude Code, and the vendored Agent
  Plugins 1.0 schemas in `harness/plugins/schemas` for Codex.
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
