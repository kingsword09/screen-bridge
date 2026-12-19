#!/usr/bin/env bash
set -euo pipefail
# Exercise the actual candidate AppKit viewer with fixed synthetic RGBA pixels. Opens a small
# synthetic window, reads its own CALayer contents, then closes it. No screen capture, network,
# credentials, Cargo/SwiftPM build, app signing or changes to recording permissions.
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
cat > "$STAGE_DIR/ViewerDependencyShim.swift" <<'EOF'
import AppKit
public typealias LSEventCallback = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>?) -> Void
// Isolate the existing v3 viewer dependency. This fixture does NOT test keyboard scancodes.
// No production framebuffer, FFI, state or coordinate implementation is copied into this shim.
enum ViewerKeys {
    static let toScancode: [UInt16: UInt16] = [:]
    static let modifierBits: [UInt16: UInt] = [:]
}
EOF
xcrun swiftc -warnings-as-errors \
  "$STAGE_DIR/ViewerDependencyShim.swift" \
  "$ROOT/host/Sources/ScreenBridgeMac/ConnectorViewerWindow.swift" \
  "$ROOT/host/Sources/ScreenBridgeMac/ConnectorViewerFFI.swift" \
  "$ROOT/host/Tests/ConnectorViewerTests.swift" \
  -o "$STAGE_DIR/connector-viewer-tests"
"$STAGE_DIR/connector-viewer-tests"
