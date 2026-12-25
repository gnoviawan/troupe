#!/usr/bin/env bash
# Prints the commit a pull_request run must diff against to see only its PR.
#
#   bash scripts/ci/pr-base.sh <pull_request.base.sha>
#
# actions/checkout checks out GitHub's merge of the PR into its base branch, so
# the first parent of HEAD is the base that went into the merge. The event's
# base.sha can be days older. A diff from it also lists what other PRs merged
# since then, and starts their Rust, macOS and Windows jobs for this PR.
#
# A HEAD that is no merge prints the argument.
set -euo pipefail

if git rev-parse --quiet --verify 'HEAD^2^{commit}' > /dev/null; then
  git rev-parse 'HEAD^1'
else
  printf '%s\n' "${1:-}"
fi
