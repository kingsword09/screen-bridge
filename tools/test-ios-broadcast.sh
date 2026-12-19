#!/usr/bin/env bash
set -euo pipefail
# Targeted macOS test using generated offscreen pixels. Does not build/sign/start an app,
# access ReplayKit or the Keychain, capture a screen, or invoke Cargo.
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
cp "$ROOT/crates/mobile-ffi/include/screenbridge_mobile.h" "$STAGE_DIR/"
cat > "$STAGE_DIR/module.modulemap" <<'EOF'
module ScreenBridgeMobileFFI { header "screenbridge_mobile.h" export * }
EOF
xcrun clang -c "$ROOT/mobile/ios/Tests/BroadcastHostFixture.c" -I "$STAGE_DIR" -o "$STAGE_DIR/host.o"
xcrun swiftc -I "$STAGE_DIR" \
  "$ROOT/mobile/ios/Shared/BroadcastSession.swift" \
  "$ROOT/mobile/ios/Broadcast/H264AccessUnit.swift" \
  "$ROOT/mobile/ios/Broadcast/BroadcastVideoPipeline.swift" \
  "$ROOT/mobile/ios/Tests/BroadcastPipelineTests.swift" \
  "$STAGE_DIR/host.o" -o "$STAGE_DIR/tests"
"$STAGE_DIR/tests"
