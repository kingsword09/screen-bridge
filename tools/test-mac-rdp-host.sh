#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
xcrun swiftc -warnings-as-errors \
    host/Sources/ScreenBridgeMac/RdpDesktopFrameStore.swift \
    host/Sources/ScreenBridgeMac/RdpDesktopCapturePolicy.swift \
    host/Sources/ScreenBridgeMac/RdpDesktopInputPolicy.swift \
    host/Tests/RdpDesktopFrameStoreTests.swift \
    -o "$work/rdp-frame-store-tests"
"$work/rdp-frame-store-tests"
