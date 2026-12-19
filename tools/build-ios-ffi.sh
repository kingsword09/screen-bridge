#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.0}"

echo "Building ScreenBridge mobile FFI for iOS (device + simulator, deployment target $IPHONEOS_DEPLOYMENT_TARGET)..."
# The crate is a Rust library (the Mac app links it as one); the static library is asked for here.
for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  # Invoke the same stable toolchain that CI installs explicitly; `cargo` may resolve to
  # a machine-wide nightly launcher whose Apple targets are absent.
  cargo +stable rustc --release -p screenbridge-mobile-ffi --lib --target "$target" --crate-type staticlib
done

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
HEADERS_DIR="$STAGE_DIR/include"
mkdir -p "$HEADERS_DIR"

cp -f "$ROOT/crates/mobile-ffi/include/screenbridge_mobile.h" "$HEADERS_DIR/screenbridge_mobile.h"
cat > "$HEADERS_DIR/module.modulemap" <<'EOF'
module ScreenBridgeMobileFFI {
    header "screenbridge_mobile.h"
    export *
}
EOF

OUT_DIR="$ROOT/mobile/ios/Frameworks/ScreenBridgeMobileFFI.xcframework"
mkdir -p "$(dirname "$OUT_DIR")"
rm -rf "$OUT_DIR"

xcodebuild -create-xcframework \
  -library "$ROOT/target/aarch64-apple-ios/release/libscreenbridge_mobile.a" \
  -headers "$HEADERS_DIR" \
  -library "$ROOT/target/aarch64-apple-ios-sim/release/libscreenbridge_mobile.a" \
  -headers "$HEADERS_DIR" \
  -output "$OUT_DIR"

echo "Generated $OUT_DIR:"
find "$OUT_DIR" -maxdepth 4
