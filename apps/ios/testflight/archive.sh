#!/usr/bin/env bash
# Builds the iPhone app for real devices without an Apple signature. Needs no secret.
#   archive.sh <build number> <output folder>
# Signing here would make a new development certificate on every fresh runner, until Apple's
# limit is reached. upload.sh signs instead.
set -euo pipefail

build_number="$1"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
cd "$(dirname "$0")/.."

xcodegen generate
project=(-project Troupe.xcodeproj -scheme Troupe -configuration Release -destination 'generic/platform=iOS')

if ! xcodebuild archive "${project[@]}" -archivePath "$out/Troupe.xcarchive" \
  CURRENT_PROJECT_VERSION="$build_number" CODE_SIGNING_ALLOWED=NO >"$out/archive.log" 2>&1; then
  grep -E 'error:|FAILED' "$out/archive.log" | head -40 || true
  tail -n 60 "$out/archive.log"
  exit 1
fi

app="$out/Troupe.xcarchive/Products/Applications/Troupe.app"
plist() { /usr/libexec/PlistBuddy -c "Print :$1" "$app/Info.plist" 2>/dev/null; }

[ "$(plist CFBundleIdentifier)" = dev.usetroupe.ios ] || { echo "Wrong bundle id: $(plist CFBundleIdentifier)" >&2; exit 1; }
[ "$(plist CFBundleVersion)" = "$build_number" ] || { echo "Wrong build number: $(plist CFBundleVersion)" >&2; exit 1; }
if ! plist ITSAppUsesNonExemptEncryption >/dev/null; then
  echo "::warning::Info.plist has no ITSAppUsesNonExemptEncryption. TestFlight holds the build until someone answers the encryption question."
fi

# The export keeps only the entitlements of an existing signature, so an app that has some gets
# a local one that needs no certificate.
entitlements="$(xcodebuild -showBuildSettings "${project[@]}" 2>/dev/null | sed -n 's/^ *CODE_SIGN_ENTITLEMENTS = //p')"
if [ -n "$entitlements" ]; then
  codesign --force --sign - --generate-entitlement-der --entitlements "$entitlements" "$app"
fi

echo "Archived version $(plist CFBundleShortVersionString), build $build_number, SDK $(plist DTSDKName), $(du -sh "$app" | cut -f1)"
