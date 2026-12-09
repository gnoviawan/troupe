# Proof for #2484 items 2, 12 and 14

## Item 2: onboarding "Check your agents"

The matrix's `Onboarding` surface is blocked: its seeded world has four projects, so the gate
never shows. `capture.ts` starts a fresh `troupe-server` with no projects and grabs the agents
step in the React client the server serves and in the Rune web build.

- `onboarding-agents-pair.png`: React (left) and Rune (right), same server and catalog.
- `onboarding-react.png`, `onboarding-rune.png`: the two frames.
- `onboarding-rune-show-all.png`: Rune after "Show all 47 agents" (Install, How to install, Ready rows).

Run on 2026-12-08 against this branch:

```sh
bun run build:web
(cd src-tauri && TERMUL_ALLOW_MISSING_CANVAS_BUNDLE=1 cargo build --release --bin troupe-server --features standalone-server)
(cd apps/rune && bash <rune checkout>/scripts/web-build.sh troupe-web --out target/web-troupe --no-html)
cp apps/rune/crates/web/index.html apps/rune/target/web-troupe/
bun tools/parity/surfaces/rune-2484-proof/capture.ts
```

The Rune web build on `dev` cannot sign in to a current server: on `wasm32-unknown-unknown`,
`std::env::consts::OS` is empty, so `client/src/device.rs` sends `"platform": ""` and the server
refuses the signed challenge (`PAIRING_INVALID_DEVICE`). These frames were taken with a local,
uncommitted patch that sends `"web"` there. That fix is outside this PR (#2528 owns the file).

Remaining difference: the Rune column sits about 6 px higher; its rows are a pixel or two shorter.

## Item 14: Sub-agents group descriptions

`subagents-pair.png` is the matrix's `c-page` step, React (left) and Rune (right):

```sh
bun run parity:matrix --only settings.app-subagents --client rune-web --against react
```

`settings.app-subagents` is not in `RUNE_SHELL_SURFACES` on `dev`; it was added locally for this
run and not committed, because `drivers/rune-apps.ts` is changed by several open PRs. Result:
`needs-review`, 7/7 actions and checks in both clients, last step 9.5% exact / 2.37% perceptual.
Both groups now read "Concurrency and nesting limits for sub-agents." and "Agent presets
available to calling chats.". The other differences on the page (row padding, the profile's
model chip, the monospace name in the footnote) were there before this change.

## Item 12: "Open issue" on the bug report toast

Filing a report needs `gh` signed in on the host, which the seeded world does not have, so there
is no frame. `bug_report_tests::a_filed_report_toasts_with_an_open_issue_action` covers it.
