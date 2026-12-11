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
    :app:assembleAgentDebug

CONTROLLER_APK="$ANDROID_DIR/app/build/outputs/apk/controller/debug/app-controller-debug.apk"
AGENT_APK="$ANDROID_DIR/app/build/outputs/apk/agent/debug/app-agent-debug.apk"
[[ -f "$CONTROLLER_APK" && -f "$AGENT_APK" ]] || { echo "controller/agent Debug APK 缺失" >&2; exit 1; }

BUILD_TOOLS="$ANDROID_HOME/build-tools"
AAPT2="$(find "$BUILD_TOOLS" -type f -name aapt2 | sort -V | tail -1)"
[[ -x "$AAPT2" ]] || { echo "Android build-tools aapt2 not found" >&2; exit 1; }
if "$AAPT2" dump permissions "$CONTROLLER_APK" | grep -q 'FOREGROUND_SERVICE_MEDIA_PROJECTION'; then
    echo "error: controller APK unexpectedly declares MediaProjection foreground-service permission" >&2
    exit 1
fi
"$AAPT2" dump permissions "$AGENT_APK" | grep -q 'FOREGROUND_SERVICE_MEDIA_PROJECTION' || {
    echo "error: agent APK is missing MediaProjection foreground-service permission" >&2
    exit 1
}

for apk in "$CONTROLLER_APK" "$AGENT_APK"; do
    echo "==> APK 构建完成: $apk"
    unzip -l "$apk" | grep -E "lib/.*/libscreenbridge_mobile\.so" || true
done
