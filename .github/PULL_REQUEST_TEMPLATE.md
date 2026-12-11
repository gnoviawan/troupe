## Summary

<!-- Describe what this PR does and WHY. Not just what changed — explain the real problem this solves. -->

-

## Related Issue

Closes #

<!-- Search existing PRs (open AND closed) for the same problem. If a duplicate exists, STOP — do not open another one. Reference prior attempts here. -->

## Type of Change

- [ ] feat: new feature
- [ ] fix: bug fix
- [ ] docs: documentation only
- [ ] style: formatting or non-functional styling changes
- [ ] refactor: internal cleanup with no behavior change
- [ ] perf: performance improvement
- [ ] test: adds or updates tests
- [ ] build: build or dependency changes
- [ ] ci: CI/CD workflow changes
- [ ] chore: maintenance or tooling
- [ ] revert: reverts a previous change

## What Changed

-

## How It Was Tested

- [ ] `bun run ci` (Biome lint + format + imports, strict mode)
- [ ] `bun run typecheck`
- [ ] `bun run test`
- [ ] `cargo clippy --all-targets -- -D warnings` (in src-tauri)
- [ ] `cargo test` (in src-tauri)
- [ ] Manual verification completed
- [ ] Not applicable

## Proof

<!-- Required. This replaces human approval of the diff. See "Proof of work" in AGENTS.md.
For each behavior claim: the command and its output, or a screenshot or recording from this branch, labeled measured, inferred, or guess.
Bug fixes: the failure before the fix and the same check passing after. Name any check you did not run and why. -->

-

## Screenshots or Recordings

<!-- Required for UI changes: both the React and the Rune client, plus the parity matrix result -->

## CI & Review Gate

<!-- You MUST wait for all CI checks AND code review (CodeRabbit / Claude) to complete before this PR is ready for merge. -->

- [ ] All CI checks pass (PR Validation, Rust Checks, Build Verification, Security Scans)
- [ ] Code review comments from CodeRabbit / Claude have been addressed or resolved
- [ ] No unresolved review findings remain

## Checklist

- [ ] My PR title follows the conventional commit format used by this repo
- [ ] I linked the related issue or explained why none exists
- [ ] I updated docs when needed
- [ ] I added or updated tests when needed
- [ ] I verified the change does not introduce unrelated modifications
- [ ] I read AGENTS.md and followed the contributor guidelines
- [ ] New features and user-visible changes ship in the Rune client with 1:1 parity, or the linked Rune PR in this stack is open
- [ ] No new Tauri-only capability (host behavior goes behind a `troupe-server` route)
- [ ] The Proof section has evidence for every behavior claim
