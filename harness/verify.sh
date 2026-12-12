#!/usr/bin/env bash
# The harness gate, run once from this directory (the repository root's verify.sh runs it first):
#   1. Rust: the agentspaces binary in rust/, its tests (a fake daemon and a real resident), and clippy;
#   2. Maven: the Java records (and their golden vectors) and the end-to-end module, which runs that
#      binary as a resident with its hooks and MCP bridge, and a Java peer in its group;
#   3. claude plugin validate, when claude is on the PATH;
#   4. the docs lint.
# Set AGENTSPACES_CLI to drive the end-to-end module with another build of the command.
# Offline once the Maven and Cargo caches hold the dependencies: pass MVN_FLAGS= CARGO_FLAGS= to go online.
set -euo pipefail
cd "$(dirname "$0")"

MVN_FLAGS="${MVN_FLAGS--o}"
CARGO_FLAGS="${CARGO_FLAGS---offline}"

echo "== grok: native component tests and clippy"
(cd grok && cargo test $CARGO_FLAGS -q && cargo clippy $CARGO_FLAGS --all-targets -q -- -D warnings)

echo "== antigravity: native component tests and clippy"
(cd antigravity && cargo test $CARGO_FLAGS -q && cargo clippy $CARGO_FLAGS --all-targets -q -- -D warnings)

echo "== rust: the agentspaces binary, its tests, clippy"
(cd rust && cargo build $CARGO_FLAGS --release -q && cargo test $CARGO_FLAGS 2>&1 | grep -E 'test result|FAILED|panicked' \
    && cargo clippy $CARGO_FLAGS --all-targets -q -- -D warnings)
AGENTSPACES_CLI="${AGENTSPACES_CLI:-$PWD/rust/target/release/agentspaces}"
echo "== the end-to-end suite drives $AGENTSPACES_CLI"

echo "== maven: records, e2e"
mvn -q $MVN_FLAGS clean install -Dharness.cli="$AGENTSPACES_CLI"
grep -h 'Tests run' records/target/surefire-reports/*.txt e2e/target/surefire-reports/*.txt | sed 's/ -- in / /'

if command -v claude >/dev/null; then
    echo "== claude plugin validate: the Claude Code plugin and the marketplace"
    claude plugin validate plugins/claude-code | tail -1
    claude plugin validate .. | tail -1
fi

if command -v agy >/dev/null; then
    echo "== Antigravity native plugin validation"
    agy plugin validate --strict antigravity/plugin
fi

echo "== docs lint: this folder's README and docs/, with the repository's lint"
node ../tools/docs-lint.mjs .

echo "== green"
