#!/usr/bin/env bash
# Builds the iPhone app for real devices without an Apple signature. Needs no secret.
#   archive.sh <build number> <output folder>
# The folder gets Troupe.xcarchive and declared.json, the entitlements the project asks for.
# Signing here would make a new development certificate on every fresh runner, until Apple's
# limit is reached. upload.sh signs instead.
set -euo pipefail

build_number="$1"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
cd "$(dirname "$0")/.."

xcodegen generate

if ! xcodebuild archive -project Troupe.xcodeproj -scheme Troupe -configuration Release \
  -destination 'generic/platform=iOS' -archivePath "$out/Troupe.xcarchive" \
  CURRENT_PROJECT_VERSION="$build_number" CODE_SIGNING_ALLOWED=NO >"$out/archive.log" 2>&1; then
  grep -E 'error:|FAILED' "$out/archive.log" | head -40 || true
  tail -n 60 "$out/archive.log"
  exit 1
fi

xcodebuild -showBuildSettings -json -project Troupe.xcodeproj -alltargets -configuration Release \
  -sdk iphoneos >"$out/settings.json" 2>/dev/null
node testflight/bundle.mjs inspect "$out/Troupe.xcarchive" "$out/settings.json" "$build_number" "$out/declared.json"

echo "Archived build $build_number, $(du -sh "$out/Troupe.xcarchive/Products/Applications/Troupe.app" | cut -f1)"
