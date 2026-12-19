#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/mobile/android"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"

if [[ ! -d "$ANDROID_HOME" ]]; then
    echo "错误：未找到 Android SDK：$ANDROID_HOME" >&2
    exit 1
fi

printf 'sdk.dir=%s\n' "$ANDROID_HOME" > "$ANDROID_DIR/local.properties"

if [[ -x "$ROOT_DIR/tools/build-android-ffi.sh" ]]; then
    echo "==> 构建 Rust mobile-ffi (.so)..."
    "$ROOT_DIR/tools/build-android-ffi.sh"
fi

echo "==> 执行 Android 单元测试并构建 controller / agent Debug APK..."
cd "$ANDROID_DIR"
./gradlew \
    :app:testControllerDebugUnitTest \
    :app:testAgentDebugUnitTest \
    :app:assembleControllerDebug \
    :app:assembleAgentDebug \
    --dependency-verification=strict

CONTROLLER_APK="$ANDROID_DIR/app/build/outputs/apk/controller/debug/app-controller-debug.apk"
AGENT_APK="$ANDROID_DIR/app/build/outputs/apk/agent/debug/app-agent-debug.apk"
[[ -f "$CONTROLLER_APK" && -f "$AGENT_APK" ]] || { echo "controller/agent Debug APK 缺失" >&2; exit 1; }

BUILD_TOOLS="$ANDROID_HOME/build-tools"
AAPT2="$(find "$BUILD_TOOLS" -type f -name aapt2 | sort -V | tail -1)"
[[ -x "$AAPT2" ]] || { echo "Android build-tools aapt2 not found" >&2; exit 1; }
if "$AAPT2" dump permissions "$CONTROLLER_APK" | grep 'FOREGROUND_SERVICE_MEDIA_PROJECTION' >/dev/null; then
    echo "error: controller APK unexpectedly declares MediaProjection foreground-service permission" >&2
    exit 1
fi
"$AAPT2" dump permissions "$AGENT_APK" | grep 'FOREGROUND_SERVICE_MEDIA_PROJECTION' >/dev/null || {
    echo "error: agent APK is missing MediaProjection foreground-service permission" >&2
    exit 1
}

python3 "$ROOT_DIR/tools/inventory_android_apk.py" \
    --build-type debug \
    --apk "controller=$CONTROLLER_APK" \
    --apk "agent=$AGENT_APK" \
    --output "$ANDROID_DIR/app/build/reports/android-debug-apk-inventory.json"

ANDROID_BUILD_REPORT_DIR="$ANDROID_DIR/app/build/reports"
ANDROID_SOURCE_COMMIT="$(git -C "$ROOT_DIR" rev-parse HEAD)"
ANDROID_SOURCE_TAG="working-tree-android-$(sed -n 's/^versionName=//p' "$ANDROID_DIR/version.properties" | tr -d '[:space:]')"
ANDROID_RUST_STABLE_VERSION="$(rustc +stable --version | awk '{print $2}')"
ANDROID_RUST_TOOLCHAIN_LABEL="rustup-$ANDROID_RUST_STABLE_VERSION"

python3 "$ROOT_DIR/tools/inventory_android_runtime.py" \
    --offline-license-metadata \
    --output "$ANDROID_BUILD_REPORT_DIR/android-runtime-dependencies.json"

ANDROID_ARM64_LIBRARY="$ANDROID_DIR/app/src/main/jniLibs/arm64-v8a/libscreenbridge_mobile.so"
ANDROID_X86_64_LIBRARY="$ANDROID_DIR/app/src/main/jniLibs/x86_64/libscreenbridge_mobile.so"
python3 "$ROOT_DIR/tools/rust_dependency_inventory.py" generate \
    --collect --cargo-toolchain stable --toolchain "$ANDROID_RUST_TOOLCHAIN_LABEL" \
    --lockfile "$ROOT_DIR/Cargo.lock" --root screenbridge-mobile-ffi \
    --target aarch64-linux-android --commit "$ANDROID_SOURCE_COMMIT" --tag "$ANDROID_SOURCE_TAG" \
    --artifact "$ANDROID_ARM64_LIBRARY" \
    --output "$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.spdx.json" \
    --scope-output "$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.scope.json"
python3 "$ROOT_DIR/tools/rust_dependency_inventory.py" verify \
    --inventory "$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.spdx.json" \
    --scope "$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.scope.json" \
    --lockfile "$ROOT_DIR/Cargo.lock" --root screenbridge-mobile-ffi \
    --target aarch64-linux-android --commit "$ANDROID_SOURCE_COMMIT" --tag "$ANDROID_SOURCE_TAG" \
    --artifact "$ANDROID_ARM64_LIBRARY"

python3 "$ROOT_DIR/tools/rust_dependency_inventory.py" generate \
    --collect --cargo-toolchain stable --toolchain "$ANDROID_RUST_TOOLCHAIN_LABEL" \
    --lockfile "$ROOT_DIR/Cargo.lock" --root screenbridge-mobile-ffi \
    --target x86_64-linux-android --commit "$ANDROID_SOURCE_COMMIT" --tag "$ANDROID_SOURCE_TAG" \
    --artifact "$ANDROID_X86_64_LIBRARY" \
    --output "$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.spdx.json" \
    --scope-output "$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.scope.json"
python3 "$ROOT_DIR/tools/rust_dependency_inventory.py" verify \
    --inventory "$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.spdx.json" \
    --scope "$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.scope.json" \
    --lockfile "$ROOT_DIR/Cargo.lock" --root screenbridge-mobile-ffi \
    --target x86_64-linux-android --commit "$ANDROID_SOURCE_COMMIT" --tag "$ANDROID_SOURCE_TAG" \
    --artifact "$ANDROID_X86_64_LIBRARY"

python3 "$ROOT_DIR/tools/map_android_apk_native_sources.py" \
    --project-root "$ROOT_DIR" \
    --package-inventory "$ANDROID_BUILD_REPORT_DIR/android-debug-apk-inventory.json" \
    --gradle-inventory "$ANDROID_BUILD_REPORT_DIR/android-runtime-dependencies.json" \
    --rust-scope "aarch64-linux-android=$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.scope.json" \
    --rust-spdx "aarch64-linux-android=$ANDROID_BUILD_REPORT_DIR/android-arm64-rust-sources.spdx.json" \
    --rust-scope "x86_64-linux-android=$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.scope.json" \
    --rust-spdx "x86_64-linux-android=$ANDROID_BUILD_REPORT_DIR/android-x86_64-rust-sources.spdx.json" \
    --output "$ANDROID_BUILD_REPORT_DIR/android-debug-native-source-bindings.json"

for variant in controller agent; do
    if [[ "$variant" == "controller" ]]; then
        variant_apk="$CONTROLLER_APK"
    else
        variant_apk="$AGENT_APK"
    fi
    python3 "$ROOT_DIR/tools/map_android_dex_classes.py" \
        --variant "$variant" \
        --build-type debug \
        --apk "$variant_apk" \
        --runtime-inventory "$ANDROID_BUILD_REPORT_DIR/android-runtime-dependencies.json" \
        --output "$ANDROID_BUILD_REPORT_DIR/android-debug-$variant-dex-class-attribution.json"
done

for apk in "$CONTROLLER_APK" "$AGENT_APK"; do
    echo "==> APK 构建完成: $apk"
    unzip -l "$apk" | grep -E "lib/.*/libscreenbridge_mobile\.so" || true
done
