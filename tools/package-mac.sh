#!/bin/zsh
# Builds the Mac app and packages it as dist/ScreenBridge.app (signed), plus the bare binary
# dist/screenbridge for running from Terminal.
#   tools/package-mac.sh              build (release), package, sign
#   tools/package-mac.sh --no-build   package what target/release already has
#
# macOS ties the Screen Recording / Accessibility grants to the bundle id and the signing
# certificate. Releases are signed with ScreenBridge's certificate ("ScreenBridge Release Signing", the
# MACOS_SIGN_P12 repository secret), so a build signed with it here, under the same bundle id,
# shares the released app's grants: allowed once, kept by every release and dev build.
#
# Signing, the first that is there:
#   $SCREENBRIDGE_SIGN_ID (identity name or SHA-1; legacy UULAN_SIGN_ID is still accepted)
#   $SCREENBRIDGE_SIGN_P12, by default local/signing/screenbridge-signing.p12 (legacy uulan path accepted),
#     password in p12-password next to it, imported into a keychain of its own under target/ (not the
#     login keychain, and not added to the keychain search list)
#   the first "Apple Development" or "Developer ID Application" identity in the keychain
#   ad-hoc: changes with every build, so the app has to be allowed again after each one
# $SCREENBRIDGE_BUNDLE_ID overrides the bundle id (legacy UULAN_BUNDLE_ID is still accepted).
set -eu
ROOT=${0:A:h:h}
DIST=$ROOT/dist
BIN=$ROOT/target/release/screenbridge
APP=$DIST/ScreenBridge.app
cd $ROOT

if [[ ${1:-} != --no-build ]]; then
  cargo build --release -p screenbridge
fi
[[ -x $BIN ]] || { echo "no $BIN: build first"; exit 1; }

version=$(sed -n 's/^version = "\(.*\)"/\1/p' client/Cargo.toml | head -1)
build=$(date +%Y%m%d%H%M)

tmp=$DIST/.ScreenBridge.app.tmp
rm -rf $tmp
mkdir -p $tmp/Contents/MacOS $tmp/Contents/Resources
cp $BIN $tmp/Contents/MacOS/ScreenBridge
cp client/macos/AppIcon.icns $tmp/Contents/Resources/
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" client/macos/Info.plist > $tmp/Contents/Info.plist
printf 'APPL????' > $tmp/Contents/PkgInfo
bundle_id=${SCREENBRIDGE_BUNDLE_ID:-${UULAN_BUNDLE_ID:-}}
if [[ -n $bundle_id ]]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $bundle_id" $tmp/Contents/Info.plist
fi

id=${SCREENBRIDGE_SIGN_ID:-${UULAN_SIGN_ID:-}}
kc_args=()
legacy_p12=$ROOT/local/signing/uulan-signing.p12
p12=${SCREENBRIDGE_SIGN_P12:-${UULAN_SIGN_P12:-$ROOT/local/signing/screenbridge-signing.p12}}
if [[ ! -f $p12 && $p12 = $ROOT/local/signing/screenbridge-signing.p12 && -f $legacy_p12 ]]; then
  # Keep using a locally installed certificate from older uulan tooling.
  p12=$legacy_p12
fi
if [[ -z $id && -f $p12 ]]; then
  kc=$ROOT/target/screenbridge-signing.keychain-db
  kpw_file=$ROOT/target/screenbridge-signing.keychain-pw
  if [[ ! -f $kc || ! -f $kpw_file || $p12 -nt $kc ]]; then
    search=("${(@f)$(security list-keychains -d user | tr -d ' "')}")
    rm -f $kc
    mkdir -p ${kc:h}
    (umask 077; openssl rand -hex 16 > $kpw_file)
    security create-keychain -p "$(<$kpw_file)" $kc
    security list-keychains -d user -s $search  # keep it out of the search list
    security set-keychain-settings $kc          # no auto-lock
    security unlock-keychain -p "$(<$kpw_file)" $kc
    security import $p12 -k $kc -P "$(<${p12:h}/p12-password)" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$(<$kpw_file)" $kc >/dev/null
  fi
  security unlock-keychain -p "$(<$kpw_file)" $kc
  id=$(security find-identity -p codesigning $kc | awk '/"ScreenBridge Release Signing"/ {print $2; exit}')
  # Existing maintainer certificates were named uulan; keep accepting that certificate during migration.
  if [[ -z $id ]]; then
    id=$(security find-identity -p codesigning $kc | awk '/"uulan Release Signing"/ {print $2; exit}')
  fi
  [[ -n $id ]] || { echo "no ScreenBridge/uulan Release Signing identity in $p12"; exit 1; }
  kc_args=(--keychain $kc)
fi
if [[ -z $id ]]; then
  id=$(security find-identity -v -p codesigning | awk '/"(Apple Development|Developer ID Application):/ {print $2; exit}')
fi
if [[ -n $id ]]; then
  codesign --force --sign "$id" $kc_args --timestamp=none $tmp
  how="signed ($(codesign -dvv $tmp 2>&1 | sed -n 's/^Authority=\([^:]*\).*/\1/p' | head -1))"
else
  codesign --force --sign - $tmp
  how="ad-hoc signed: Screen Recording / Accessibility must be allowed again after each update"
fi
codesign --verify --strict $tmp

# Swap in. For a running app macOS checks Screen Recording against its executable, which must
# still exist, and the bundle at the path it was launched from, which must carry the same
# signature identity. Delete the old bundle and the running ScreenBridge fails every capture until it
# is restarted; rename it and put the new one in its place and it keeps working. So a bundle
# ScreenBridge still runs from is kept as dist/.ScreenBridge.app.old-* and removed by a later run once unused.
pids_of() {
  { lsof -t $1/Contents/MacOS/ScreenBridge 2>/dev/null; lsof -t $1/Contents/MacOS/uulan 2>/dev/null; } | sort -u | tr '\n' ' '
}
for stale in $DIST/.ScreenBridge.app.old-*(N) $APP.old(N); do
  if [[ -z $(pids_of $stale) ]]; then rm -rf $stale; fi
done
running=
if [[ -e $APP ]]; then
  running=$(pids_of $APP)
  prev=$DIST/.ScreenBridge.app.old-$(date +%s)
  mv $APP $prev
  mv $tmp $APP
  if [[ -z $running ]]; then rm -rf $prev; fi
else
  mv $tmp $APP
fi
cp $BIN $DIST/.screenbridge.tmp && mv -f $DIST/.screenbridge.tmp $DIST/screenbridge
echo "dist/ScreenBridge.app $version ($build), ${bundle_id:-io.github.kingsword09.screenbridge}, $how"
if [[ -n $running ]]; then
  echo "ScreenBridge (pid ${running% }) still runs the previous build: quit and reopen it to use this one"
fi
