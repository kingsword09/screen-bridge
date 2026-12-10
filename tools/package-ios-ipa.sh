#!/usr/bin/env bash
# Builds the iOS app unsigned: dist/screenbridge-ios-<version>-unsigned.ipa (version: MARKETING_VERSION
# in mobile/ios/project.yml). No Apple developer account: people install it by signing it with
# their own Apple ID (AltStore, SideStore, Sideloadly) or with TrollStore.
#   tools/package-ios-ipa.sh             Rust library, then the app
#   tools/package-ios-ipa.sh --skip-ffi  the app only (tools/build-ios-ffi.sh already ran)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IOS_DIR="$ROOT/mobile/ios"
XCODEGEN_BIN="${XCODEGEN_BIN:-$(command -v xcodegen || true)}"

version=$(sed -n 's/^ *MARKETING_VERSION: *"\{0,1\}\([0-9][0-9.]*\)"\{0,1\} *$/\1/p' "$IOS_DIR/project.yml" | head -1)
if [[ ! $version =~ ^([0-9]+)\.([0-9]{1,2})\.([0-9]{1,2})$ ]]; then
  echo "MARKETING_VERSION in $IOS_DIR/project.yml must be major.minor.patch: '$version'" >&2
  exit 1
fi
build=$((BASH_REMATCH[1] * 10000 + 10#${BASH_REMATCH[2]} * 100 + 10#${BASH_REMATCH[3]}))

if [[ ${1:-} != --skip-ffi ]]; then
  "$ROOT/tools/build-ios-ffi.sh"
fi
if [[ -z $XCODEGEN_BIN || ! -x $XCODEGEN_BIN ]]; then
  echo "error: xcodegen not found (brew install xcodegen, or set XCODEGEN_BIN)" >&2
  exit 1
fi
(cd "$IOS_DIR" && "$XCODEGEN_BIN" generate --quiet --spec project.yml)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
xcodebuild \
  -project "$IOS_DIR/ScreenBridgeIOS.xcodeproj" \
  -scheme ScreenBridgeIOS \
  -configuration Release \
  -destination "generic/platform=iOS" \
  -archivePath "$work/screenbridge-ios.xcarchive" \
  -derivedDataPath "$work/DerivedData" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
  CURRENT_PROJECT_VERSION="$build" \
  -quiet archive

app=$(find "$work/screenbridge-ios.xcarchive/Products/Applications" -maxdepth 1 -name '*.app' | head -1)
[[ -n $app ]] || { echo "no .app in the archive" >&2; exit 1; }
mkdir -p "$work/Payload"
cp -R "$app" "$work/Payload/"
nightly_sha=${SCREENBRIDGE_NIGHTLY_SHA:-${UULAN_NIGHTLY_SHA:-}}
if [[ -n $nightly_sha ]]; then
  plist="$work/Payload/$(basename "$app")/Info.plist"
  /usr/libexec/PlistBuddy -c "Delete :ScreenBridgeNightlySHA" "$plist" 2>/dev/null || true
  /usr/libexec/PlistBuddy -c "Add :ScreenBridgeNightlySHA string $nightly_sha" "$plist"
fi
(cd "$work" && zip -qry screenbridge.ipa Payload)

mkdir -p "$ROOT/dist"
mv -f "$work/screenbridge.ipa" "$ROOT/dist/screenbridge-ios-$version-unsigned.ipa"
echo "dist/screenbridge-ios-$version-unsigned.ipa ($version, build $build, unsigned)"
