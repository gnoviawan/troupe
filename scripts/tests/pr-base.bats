#!/usr/bin/env bats

load "helpers.bash"

setup() {
  make_tmp
  unset "${!GIT_@}"
  mkdir "$TERMUL_TEST_TMP_DIR/repo"
  cd "$TERMUL_TEST_TMP_DIR/repo"
  git init -q -b dev
  git config user.name t
  git config user.email t@t
  git config commit.gpgsign false
  commit base.txt
  EVENT_BASE=$(git rev-parse HEAD)
}

teardown() {
  cd /
  cleanup_tmp
}

commit() {
  echo x > "$1"
  git add "$1"
  git commit -q -m "$1"
}

pr_base() {
  bash "$TERMUL_TEST_REPO_ROOT/scripts/ci/pr-base.sh" "$@"
}

@test "a PR merged into a newer dev is diffed against that dev" {
  git checkout -q -b pr
  commit pr.txt
  git checkout -q dev
  commit other-pr.txt
  dev=$(git rev-parse HEAD)
  git checkout -q --detach
  git merge -q --no-ff -m merge pr

  # What the event's base.sha gives: the other PR's file too.
  [ "$(git diff --name-only "$EVENT_BASE" HEAD | wc -l)" -eq 2 ]

  run pr_base "$EVENT_BASE"
  [ "$status" -eq 0 ]
  [ "$output" = "$dev" ]
  [ "$(git diff --name-only "$output" HEAD)" = "pr.txt" ]
}

@test "a checkout that is no merge keeps the event's base" {
  commit pr.txt
  run pr_base "$EVENT_BASE"
  [ "$status" -eq 0 ]
  [ "$output" = "$EVENT_BASE" ]
}

@test "a missing base stays empty, so the callers run every job" {
  run pr_base
  [ "$status" -eq 0 ]
  [ "$output" = "" ]
}
