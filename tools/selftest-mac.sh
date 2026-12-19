#!/bin/zsh
# Self-test on this Mac alone (no second computer): ScreenBridge's host and viewer against each other
# over 127.0.0.1 — `screenbridge --selftest`, host/Sources/ScreenBridgeMac/SelfTest.swift. Runs an
# explicit ScreenBridge.app bundle (default: /Applications/ScreenBridge.app), uses that bundle's
# existing Screen Recording permission, and never builds, signs, or requests permission. The running app, its host (port 47800)
# and host.log are left alone. Report on stdout, details in ~/Library/Logs/ScreenBridge/selftest.log.
#   tools/selftest-mac.sh [SECONDS]     SECONDS of streaming in the middle (default 5)
# Exit code: 0 passed, 1 a check failed, 2 couldn't run.
set -u
app=${SCREENBRIDGE_APP:-${UULAN_APP:-/Applications/ScreenBridge.app}}
bin=$app/Contents/MacOS/ScreenBridge
if [[ ! -x $bin ]]; then
  # Permit running the test from an app bundle installed by a pre-rename build.
  bin=$app/Contents/MacOS/uulan
fi
[[ -x $bin ]] || { echo "no ScreenBridge executable in the selected app bundle: $app (set SCREENBRIDGE_APP to an existing, already authorized bundle)"; exit 2; }
exec "$bin" --selftest "${1:-5}"
