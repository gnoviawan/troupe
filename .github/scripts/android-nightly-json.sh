#!/usr/bin/env bash
# Writes what the nightly Android app reads about the newest version of itself (troupe-staging.json).
#
#   android-nightly-json.sh <apk> <version code> <version name> <commit> < what is new, a line for each change
#
# The app compares `versionCode` with its own, and takes the APK beside this file only with this `size`
# and `sha256`. The lines are somebody's commit titles, so jq writes them and nothing here reads them.
# The app reads at most 64 KB of this, so each line is cut at 200 letters.
set -euo pipefail
apk=$1 code=$2 name=$3 commit=$4

jq -nR \
  --argjson versionCode "$code" \
  --arg versionName "$name" \
  --arg commit "$commit" \
  --argjson size "$(stat -c %s "$apk")" \
  --arg sha256 "$(sha256sum "$apk" | cut -d ' ' -f 1)" \
  '{$versionCode, $versionName, $commit, $size, $sha256, whatsNew: [limit(50; inputs | select(. != "") | .[:200])]}'
