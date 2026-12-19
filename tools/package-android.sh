#!/usr/bin/env bash
# Builds signed controller and agent APKs from isolated Android flavors.
#   tools/package-android.sh             Rust library, then both APKs
#   tools/package-android.sh --skip-ffi  APKs only (tools/build-android-ffi.sh already ran)
#
# Every Android release must be signed with the same key, or installed copies can't update.
# The key comes from SCREENBRIDGE_ANDROID_KEYSTORE* (legacy UULAN_ANDROID_KEYSTORE* is still
# accepted; CI maps the ANDROID_KEYSTORE* secrets), else
# mobile/android/keystore.properties, else ~/screenbridge-android-release.properties (see
# mobile/android/app/build.gradle.kts). Fails without one, and when either APK's certificate isn't
# the established ScreenBridge release certificate (RELEASE_CERT_SHA256 below).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT/mobile/android"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
# SHA-256 of the certificate in ~/screenbridge-android-release.jks (made 2026-12-08, valid to 2126).
RELEASE_CERT_SHA256=46255d7b22b35ccb176906c44e5dccb139fc4c6af003326b192e2028a642189a

version=$(sed -n 's/^versionName=//p' "$ANDROID_DIR/version.properties" | tr -d '[:space:]')
[[ -n $version ]] || { echo "no versionName in $ANDROID_DIR/version.properties" >&2; exit 1; }

if [[ ${1:-} != --skip-ffi ]]; then
  "$ROOT/tools/build-android-ffi.sh"
fi

printf 'sdk.dir=%s\n' "$ANDROID_HOME" > "$ANDROID_DIR/local.properties"
controller_apk="$ANDROID_DIR/app/build/outputs/apk/controller/release/app-controller-release.apk"
agent_apk="$ANDROID_DIR/app/build/outputs/apk/agent/release/app-agent-release.apk"
rm -rf "$ANDROID_DIR/app/build/outputs/apk/controller/release" "$ANDROID_DIR/app/build/outputs/apk/agent/release"
(cd "$ANDROID_DIR" && ./gradlew -q :app:assembleControllerRelease :app:assembleAgentRelease --dependency-verification=strict)
for apk in "$controller_apk" "$agent_apk"; do
  if [[ ! -f $apk ]]; then
    echo "no signed flavor APK at $apk: no release key (see the top of this script)" >&2
    exit 1
  fi
done

apksigner=$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
for apk in "$controller_apk" "$agent_apk"; do
  cert=$("$apksigner" verify --print-certs "$apk" | sed -n 's/^.*Signer.* certificate SHA-256 digest: //p' | head -1)
  if [[ $cert != "$RELEASE_CERT_SHA256" ]]; then
    echo "$apk is signed with certificate $cert, not the configured release certificate" >&2
    exit 1
  fi
done

mkdir -p "$ROOT/dist"
cp "$controller_apk" "$ROOT/dist/.screenbridge-android.apk.tmp"
mv -f "$ROOT/dist/.screenbridge-android.apk.tmp" "$ROOT/dist/screenbridge-android-$version.apk"
cp "$agent_apk" "$ROOT/dist/.screenbridge-android-agent.apk.tmp"
mv -f "$ROOT/dist/.screenbridge-android-agent.apk.tmp" "$ROOT/dist/screenbridge-android-agent-$version.apk"

report_dir="$ANDROID_DIR/app/build/reports"
mkdir -p "$report_dir"
python3 "$ROOT/tools/inventory_android_runtime.py" \
  --offline-license-metadata \
  --output "$report_dir/android-runtime-dependencies.json"
python3 "$ROOT/tools/map_android_dex_classes.py" \
  --variant controller \
  --build-type release \
  --apk "$ROOT/dist/screenbridge-android-$version.apk" \
  --runtime-inventory "$report_dir/android-runtime-dependencies.json" \
  --output "$report_dir/android-release-controller-dex-class-attribution.json"
python3 "$ROOT/tools/map_android_dex_classes.py" \
  --variant agent \
  --build-type release \
  --apk "$ROOT/dist/screenbridge-android-agent-$version.apk" \
  --runtime-inventory "$report_dir/android-runtime-dependencies.json" \
  --output "$report_dir/android-release-agent-dex-class-attribution.json"

echo "dist/screenbridge-android-$version.apk (controller, signed with the established release key)"
echo "dist/screenbridge-android-agent-$version.apk (agent, signed with the established release key)"
