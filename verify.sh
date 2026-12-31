#!/usr/bin/env bash
# Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
# The agentspaces-pws gate, run once from this directory: the harness's gate first (harness/verify.sh: its
# Rust binaries and tests, the harness records and end-to-end module, which it installs for the PWS to build
# against, the plugins, and its docs), then the PWS's Maven build with its tests, then the SFS Planner jar
# (sfs-planner/) with its spike test, then the docs lint.
# Offline once the Maven and Cargo caches hold the dependencies: pass MVN_FLAGS= CARGO_FLAGS= to go online.
set -euo pipefail
cd "$(dirname "$0")"
MVN_FLAGS="${MVN_FLAGS--o}"

echo "==== harness"
./harness/verify.sh

echo "==== pws"
echo "== maven"
mvn -q $MVN_FLAGS clean install
grep -h 'Tests run' target/surefire-reports/*.txt | sed 's/ -- in / /'

echo "==== sfs-planner"
(cd sfs-planner && mvn -q $MVN_FLAGS clean install && grep -h 'Tests run' target/surefire-reports/*.txt | sed 's/ -- in / /')

echo "== docs lint"
node tools/docs-lint.mjs

echo "== green"
