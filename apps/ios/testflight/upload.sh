#!/usr/bin/env bash
# Signs the archive for distribution and uploads it to App Store Connect.
#   upload.sh <folder of archive.sh> <folder for the key>
# Reads ASC_KEY_ID, ASC_ISSUER_ID, ASC_KEY_P8 and APPLE_TEAM_ID. Apple signs with the team's
# cloud-managed certificate: no certificate is made or stored here, so none can run out.
# The caller deletes the folder with the key.
set -euo pipefail

archive="$1/Troupe.xcarchive"
declared="$1/declared.json"
work="$2"
here="$(cd "$(dirname "$0")" && pwd)"

trimmed() {
  local value="${!1//[[:space:]]/}"
  echo "::add-mask::$value" >&2
  printf '%s' "$value"
}
key_id="$(trimmed ASC_KEY_ID)"
issuer_id="$(trimmed ASC_ISSUER_ID)"
team_id="$(trimmed APPLE_TEAM_ID)"

umask 077
mkdir -p "$work"
printf '%s\n' "$ASC_KEY_P8" | tr -d '\r' >"$work/key.p8"

# export_to <export|upload>: signs the archive, then keeps the app here or sends it to Apple.
export_to() {
  cat >"$work/$1.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$1</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>${team_id}</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
  <key>uploadSymbols</key><true/>
</dict>
</plist>
PLIST
  xcodebuild -exportArchive \
    -archivePath "$archive" \
    -exportPath "$work/$1" \
    -exportOptionsPlist "$work/$1.plist" \
    -allowProvisioningUpdates \
    -authenticationKeyPath "$work/key.p8" \
    -authenticationKeyID "$key_id" \
    -authenticationKeyIssuerID "$issuer_id"
}

# The export takes the entitlements from an existing signature, so the archive gets a local one.
APPLE_TEAM_ID="$team_id" node "$here/bundle.mjs" sign "$archive" "$declared"

# An app that lost an entitlement still uploads and installs, and then fails on the phone.
export_to export
unzip -q "$work"/export/*.ipa -d "$work/signed"
APPLE_TEAM_ID="$team_id" node "$here/bundle.mjs" verify "$work/signed/Payload" "$declared"

export_to upload
