#!/usr/bin/env bash
# Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0.
#
# Fills in the Homebrew formula for one release:
#   packaging/homebrew/formula.sh <version> <directory of agentspaces-<version>-<target>.tar.gz> [base URL]
# The base URL defaults to the GitHub release of tag v<version>. Prints the formula on stdout and fails
# when a target's archive is missing.
set -euo pipefail
version=$1
dir=$2
base=${3:-https://github.com/badmonkeyai/agentspaces-pws/releases/download/v$version}
template="$(dirname "$0")/agentspaces.rb.in"
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
formula=$(sed -e "s|@VERSION@|$version|g" -e "s|@BASE@|$base|g" "$template")
for target in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-gnu x86_64-unknown-linux-gnu; do
    archive="$dir/agentspaces-$version-$target.tar.gz"
    [ -f "$archive" ] || { echo "formula.sh: no $archive" >&2; exit 1; }
    formula=${formula//@SHA_$target@/$(sha "$archive")}
done
printf '%s\n' "$formula"
