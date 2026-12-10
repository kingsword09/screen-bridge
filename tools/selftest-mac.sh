#!/bin/zsh
# Self-test on this Mac alone (no second computer): ScreenBridge's host and viewer against each other
# over 127.0.0.1 — `screenbridge --selftest`, host/Sources/ScreenBridgeMac/SelfTest.swift. Runs dist/ScreenBridge.app's
# binary, which uses the app's Screen Recording permission; the running app, its host (port 47800)
# and host.log are left alone. Report on stdout, details in ~/Library/Logs/ScreenBridge/selftest.log.
#   tools/selftest-mac.sh [SECONDS]     SECONDS of streaming in the middle (default 5)
# Exit code: 0 passed, 1 a check failed, 2 couldn't run.
set -u
DIR=${0:A:h:h}
app=${SCREENBRIDGE_APP:-${UULAN_APP:-$DIR/dist/ScreenBridge.app}}
bin=$app/Contents/MacOS/ScreenBridge
if [[ ! -x $bin ]]; then
  # Permit running the test from an app bundle installed by a pre-rename build.
  bin=$app/Contents/MacOS/uulan
fi
[[ -x $bin ]] || { echo "no ScreenBridge executable in $app - run tools/package-mac.sh first"; exit 2; }
exec "$bin" --selftest "${1:-5}"
