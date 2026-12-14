#!/usr/bin/env bash
# Sign, package and notarize the macOS build.
#
# Usage: sign-macos.sh <app-bundle> <dmg-output>
#
# Inputs (all optional; missing credentials produce an unsigned build):
#   MACOS_CERTIFICATE_P12      base64 Developer ID Application certificate (.p12)
#   MACOS_CERTIFICATE_PASSWORD password for the .p12
#   MACOS_SIGNING_IDENTITY     e.g. "Developer ID Application: Name (TEAMID)"
#   MACOS_NOTARY_KEY_P8        base64 App Store Connect API key (.p8)
#   MACOS_NOTARY_KEY_ID        key id for the API key
#   MACOS_NOTARY_ISSUER        issuer UUID for the API key
#   MACOS_SIGNING_REQUIRED     "true" fails the build instead of shipping an
#                              unsigned artifact. Anything else is a warning.
#
# Nothing here runs on a developer machine: this script is called from
# .github/workflows/release.yml only. Secrets never reach the repository or
# the build log.

set -euo pipefail

APP="${1:?usage: sign-macos.sh <app-bundle> <dmg-output>}"
DMG="${2:?usage: sign-macos.sh <app-bundle> <dmg-output>}"
ENTITLEMENTS=".github/scripts/entitlements-macos.plist"
REQUIRED="${MACOS_SIGNING_REQUIRED:-false}"
STATUS_FILE="dist-assets/macos-signing-status.txt"

mkdir -p dist-assets "$(dirname "$DMG")"

skip() {
  if [ "$REQUIRED" = "true" ]; then
    echo "::error::$1"
    exit 1
  fi
  echo "::warning::$1"
  echo "unsigned" > "$STATUS_FILE"
  # An unsigned build still needs a working disk image.
  package_dmg
  exit 0
}

package_dmg() {
  local stage
  stage="$(dirname "$APP")"
  ln -sfn /Applications "$stage/Applications"
  rm -f "$DMG"
  hdiutil create -volname "PDM" -srcfolder "$stage" -ov -format UDZO "$DMG"
}

[ -n "${MACOS_CERTIFICATE_P12:-}" ] || skip "macOS signing certificate is not configured"
[ -n "${MACOS_SIGNING_IDENTITY:-}" ] || skip "MACOS_SIGNING_IDENTITY is not set"

KEYCHAIN="$RUNNER_TEMP/pdm-signing.keychain-db"
KEYCHAIN_PASSWORD="$(uuidgen)"
CERT_FILE="$RUNNER_TEMP/pdm-cert.p12"

cleanup() {
  security delete-keychain "$KEYCHAIN" 2>/dev/null || true
  rm -f "$CERT_FILE" "$RUNNER_TEMP/pdm-notary.p8"
}
trap cleanup EXIT

echo "$MACOS_CERTIFICATE_P12" | base64 --decode > "$CERT_FILE"
security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
security set-keychain-settings -lut 3600 "$KEYCHAIN"
security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN"
security import "$CERT_FILE" -k "$KEYCHAIN" \
  -P "${MACOS_CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: \
  -s -k "$KEYCHAIN_PASSWORD" "$KEYCHAIN" > /dev/null
echo "$KEYCHAIN" > "$RUNNER_TEMP/pdm-keychain-path"
security list-keychains -d user -s "$KEYCHAIN" $(security list-keychains -d user | tr -d '"')

# Sign the nested binaries first, then the bundle that contains them.
for binary in pdm pdm-native-host pdm-cli; do
  codesign --force --timestamp --options runtime \
    --entitlements "$ENTITLEMENTS" \
    --sign "$MACOS_SIGNING_IDENTITY" "$APP/Contents/MacOS/$binary"
done
codesign --force --timestamp --options runtime \
  --entitlements "$ENTITLEMENTS" \
  --sign "$MACOS_SIGNING_IDENTITY" "$APP"
codesign --verify --strict --verbose=2 "$APP"
echo "Signed app bundle with Developer ID"

package_dmg

if [ -n "${MACOS_NOTARY_KEY_P8:-}" ] && [ -n "${MACOS_NOTARY_KEY_ID:-}" ] \
  && [ -n "${MACOS_NOTARY_ISSUER:-}" ]; then
  echo "$MACOS_NOTARY_KEY_P8" | base64 --decode > "$RUNNER_TEMP/pdm-notary.p8"
  xcrun notarytool submit "$DMG" \
    --key "$RUNNER_TEMP/pdm-notary.p8" \
    --key-id "$MACOS_NOTARY_KEY_ID" \
    --issuer "$MACOS_NOTARY_ISSUER" \
    --wait
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  echo "signed-and-notarized" > "$STATUS_FILE"
  echo "Notarized and stapled $DMG"
else
  echo "signed-not-notarized" > "$STATUS_FILE"
  echo "::warning::macOS notarization credentials are not configured; the DMG is signed but not notarized"
fi

# The signed app bundle is what the installer manifest hashes, so refresh it.
rm -rf "$RUNNER_TEMP/pdm-notary.p8"
