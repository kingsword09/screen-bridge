#!/bin/zsh
# Wraps dist/ScreenBridge.app (tools/package-mac.sh) in the installer package dist/ScreenBridge.pkg:
#   tools/package-mac-pkg.sh [OUT.pkg]
#
# The package is how a Mac installs and updates ScreenBridge (installer/macos):
#   scripts/preinstall    quits every running ScreenBridge, notes the installed copy's signature
#   scripts/postinstall   clears Screen Recording / Accessibility when the new build is signed
#                         differently (they no longer apply but still show as on), starts ScreenBridge
#   distribution.xml      Apple silicon, macOS 13+, /Applications; resources/: its pages
#
# $SCREENBRIDGE_PKG_SIGN_ID (or legacy $UULAN_PKG_SIGN_ID): a "Developer ID Installer" identity to sign the package with. Without one
# it is unsigned, and a downloaded copy has to be allowed once in System Settings › Privacy &
# Security; the app it installs is not quarantined, so it opens without asking.
set -eu
ROOT=${0:A:h:h}
APP=$ROOT/dist/ScreenBridge.app
OUT=${1:-$ROOT/dist/ScreenBridge.pkg}
[[ $OUT = /* ]] || OUT=$PWD/$OUT
[[ -d $APP ]] || { echo "no $APP: run tools/package-mac.sh first"; exit 1 }

plist=$APP/Contents/Info.plist
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' $plist)
id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' $plist)

work=$(mktemp -d)
trap 'rm -rf $work' EXIT
mkdir -p $work/root $work/pkgs
ditto $APP $work/root/ScreenBridge.app

# /Applications only. By default Installer "relocates" a bundle to wherever a copy with the same
# id already is (an old zip download in ~/Downloads, say) and updates that one instead.
pkgbuild --analyze --root $work/root $work/component.plist >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO $work/component.plist

pkgbuild --root $work/root --component-plist $work/component.plist --identifier $id.pkg --version $version \
  --install-location /Applications --scripts $ROOT/installer/macos/scripts $work/pkgs/screenbridge-app.pkg >/dev/null
sed -e "s/@VERSION@/$version/g" -e "s/@PKGID@/$id.pkg/g" $ROOT/installer/macos/distribution.xml >$work/distribution.xml
sign=()
pkg_sign_id=${SCREENBRIDGE_PKG_SIGN_ID:-${UULAN_PKG_SIGN_ID:-}}
[[ -n $pkg_sign_id ]] && sign=(--sign $pkg_sign_id)
productbuild --distribution $work/distribution.xml --package-path $work/pkgs \
  --resources $ROOT/installer/macos/resources $sign $work/out.pkg >/dev/null

mkdir -p ${OUT:h}
mv -f $work/out.pkg $OUT
echo "${OUT#$ROOT/} $version ($id, ${${pkg_sign_id:+signed}:-unsigned})"
