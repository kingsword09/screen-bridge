#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
xcrun swiftc -warnings-as-errors host/Sources/ScreenBridgeMac/MacTrackpad.swift \
    host/Tests/MacTrackpadTests.swift -o "$work/mac-trackpad"
"$work/mac-trackpad" "$@"
