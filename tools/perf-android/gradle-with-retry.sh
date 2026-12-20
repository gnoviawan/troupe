#!/usr/bin/env bash
# Runs one Gradle command in a project directory and retries it once on failure.
#
# The perf gate builds two trees in one job, so it hits Maven Central twice. A 429 on a cold
# dependency cache fails the build through no fault of the change; one retry clears it. A real
# compile error costs one extra attempt and still fails.
#
# Usage: gradle-with-retry.sh <project-dir> <gradle argument>...
set -uo pipefail

if [ "$#" -lt 2 ]; then
  echo "usage: $0 <project-dir> <gradle argument>..." >&2
  exit 2
fi

dir=$1
shift

for attempt in 1 2; do
  echo "Gradle attempt $attempt in $dir: ./gradlew $*"
  status=0
  ( cd "$dir" && ./gradlew "$@" ) || status=$?
  if [ "$status" -eq 0 ]; then
    exit 0
  fi
  if [ "$attempt" -ge 2 ]; then
    echo "::error::Gradle failed twice in $dir (last exit $status)"
    exit "$status"
  fi
  echo "::warning title=Gradle retry::Gradle exited $status in $dir. Retrying once: a 429 on a cold dependency cache or a cache hiccup is a flake, not a failed gate."
  sleep 30
done
