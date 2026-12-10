#!/bin/bash
set -euo pipefail
umask 077

if [[ $# != 6 ]]; then
  echo 'Check 7 C19: usage: scripts/sign-on-mini.sh <native tauri dmg> <sha256> <new work dir> <production|staging> <version> <electron-macos-sign executable>' >&2
  exit 2
fi
: "${HANAMESH_SIGN_IDENTITY:?Set the authorized Developer ID Application identity}"
: "${HANAMESH_NOTARY_PROFILE:?Set the authorized notarytool keychain profile}"
repo="$(cd "$(dirname "$0")/.." && pwd -P)"
input="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
expected_sha="$2"
work="$3"
export HANAMESH_CHANNEL="$4"
version="$5"
nested_signer="$(cd "$(dirname "$6")" && pwd -P)/$(basename "$6")"
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]]
[[ -f "$input" && ! -L "$input" && "$input" == *.dmg && -x "$nested_signer" ]]
[[ "$expected_sha" =~ ^[0-9a-f]{64}$ ]]
[[ "$(shasum -a 256 "$input" | cut -d ' ' -f 1)" == "$expected_sha" ]]
node -e 'if (process.versions.node !== "24.13.1") throw new Error("Use Node 24.13.1")'
mkdir "$work"
work="$(cd "$work" && pwd -P)"
cd "$work"
(( $(df -Pk "$work" | awk 'NR == 2 {print $4}') >= 10 * 1024 * 1024 ))

stage=preflight
mounted=''
finish() {
  local rc=$?
  if [[ -n "$mounted" ]] && ! hdiutil detach "$mounted" >> mount.log 2>&1; then rc=1; fi
  printf '%s\t%s\t%s\n' "$(date -u +%FT%TZ)" "$rc" "$stage" > terminal.tsv
  exit "$rc"
}
trap finish EXIT

step() { stage="$1"; printf 'Check 7 C19: %s\n' "$stage"; }

mkdir source-mount finished-mount stage-volume unsigned delivery
unsigned="$(node "$repo/packaging/hanamesh.mjs" stage-installer "$input" "$work/unsigned" "$version")"
[[ "$(shasum -a 256 "$unsigned" | cut -d ' ' -f 1)" == "$expected_sha" ]]
hdiutil verify "$unsigned" > input-dmg-verify.log 2>&1
printf 'Y\n' | hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$work/source-mount" "$unsigned" >> mount.log 2>&1
mounted="$work/source-mount"
volume="$(diskutil info -plist "$mounted" | /usr/bin/plutil -extract VolumeName raw -)"
/usr/bin/ditto "$mounted" "$work/stage-volume"
hdiutil detach "$mounted" >> mount.log 2>&1 || { mounted=''; exit 1; }
mounted=''

apps=(stage-volume/*.app)
[[ ${#apps[@]} == 1 && -d "${apps[0]}" ]]
app="$work/${apps[0]}"
node "$repo/packaging/hanamesh.mjs" verify-installer "$app" "$version" > unsigned-installer.jsonl
executable="$(/usr/bin/plutil -extract CFBundleExecutable raw -o - "$app/Contents/Info.plist")"
[[ "$executable" == deepseek-harness-desktop ]]
[[ "$(lipo -archs "$app/Contents/MacOS/$executable")" == arm64 ]]
codesign --verify --deep --strict "$app" > unsigned-app-verify.log 2>&1
python3 "$repo/scripts/macos-bundle-parity.py" "$app" > before.json

keychain=()
if [[ -n "${HANAMESH_SIGN_KEYCHAIN:-}" ]]; then keychain=(--keychain "$HANAMESH_SIGN_KEYCHAIN"); fi
export APPLE_SIGNING_IDENTITY="$HANAMESH_SIGN_IDENTITY"
step signing-nested-resources
"$nested_signer" "$app/Contents/Resources/runtime" "$app/Contents/Resources/resources" > nested-sign.log 2>&1
step signing-app
codesign --display --entitlements :- "$app" > preserved-entitlements.plist 2> entitlements-display.log
entitlements=()
if [[ -s preserved-entitlements.plist ]]; then
  plutil -lint preserved-entitlements.plist
  entitlements=(--entitlements preserved-entitlements.plist)
fi
codesign --force --timestamp --options runtime --sign "$HANAMESH_SIGN_IDENTITY" ${keychain[@]+"${keychain[@]}"} ${entitlements[@]+"${entitlements[@]}"} "$app" > app-sign.log 2>&1
codesign --verify --deep --strict "$app" > app-verify.log 2>&1
codesign -dvv "$app" 2>&1 | awk '/^Authority=Developer ID Application:/{print "Authority=Developer ID Application"}' > app-identity.txt
grep -Fx 'Authority=Developer ID Application' app-identity.txt
python3 "$repo/scripts/macos-bundle-parity.py" "$app" > after.json
cmp before.json after.json

notarize() {
  local submission="$1" staple="$2" label="$3"
  xcrun notarytool submit "$submission" --keychain-profile "$HANAMESH_NOTARY_PROFILE" ${keychain[@]+"${keychain[@]}"} --wait --timeout 40m --output-format json > "$label-notary.json" 2> "$label-notary.stderr"
  python3 -c 'import json, sys; sys.exit(json.load(open(sys.argv[1]))["status"] != "Accepted")' "$label-notary.json"
  xcrun stapler staple "$staple" > "$label-staple.log" 2>&1
  xcrun stapler validate "$staple" >> "$label-staple.log" 2>&1
}

step notarizing-app
ditto -c -k --keepParent "$app" app-for-notary.zip
notarize app-for-notary.zip "$app" app
spctl --assess --type execute --verbose=2 "$app" > app-gatekeeper.log 2>&1
step signing-dmg
dmg="$work/delivery/$(basename "$unsigned")"
hdiutil create -srcfolder "$work/stage-volume" -volname "$volume" -fs HFS+ -format UDZO "$dmg" > dmg-create.log 2>&1
codesign --timestamp --sign "$HANAMESH_SIGN_IDENTITY" ${keychain[@]+"${keychain[@]}"} "$dmg" > dmg-sign.log 2>&1
codesign --verify --strict "$dmg" > dmg-verify.log 2>&1
step notarizing-dmg
notarize "$dmg" "$dmg" dmg
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg" > dmg-gatekeeper.log 2>&1
hdiutil verify "$dmg" > signed-dmg-verify.log 2>&1

step mounted-final-readback
printf 'Y\n' | hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$work/finished-mount" "$dmg" >> mount.log 2>&1
mounted="$work/finished-mount"
signed="$mounted/$(basename "$app")"
codesign --verify --deep --strict "$signed" > mounted-app-signature.log 2>&1
xcrun stapler validate "$signed" > mounted-app-staple.log 2>&1
spctl --assess --type execute --verbose=2 "$signed" > mounted-app-gatekeeper.log 2>&1
python3 "$repo/scripts/macos-bundle-parity.py" "$signed" > mounted.json
cmp before.json mounted.json
hdiutil detach "$mounted" >> mount.log 2>&1 || { mounted=''; exit 1; }
mounted=''
(cd delivery && shasum -a 256 "$(basename "$dmg")" > SHA256SUMS)
node "$repo/packaging/hanamesh.mjs" verify-delivery delivery "$version"
step complete
