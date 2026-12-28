# AGENTS.md

<!-- bmad:context -->
<!-- Verified 2026-10-03 against 1882471d. Managed by bmad-project-context; edits inside this block are replaced on refresh. Keep anything you want preserved outside the markers. -->

## Troupe main app

Troupe is a Tauri 2 desktop application with a React/TypeScript renderer and Rust runtime. Troupe is moving to Rune: the Rust client in `apps/rune/` replaces the React renderer and the Tauri shell, and Tauri will be removed. Until then both clients ship, so read "Rune migration" below before any feature or UI change. The same Rust crate supports desktop shared-live remote access, the standalone `troupe-server`, and a responsive browser client. These instructions cover the main application and exclude `landing/`. Deeper documentation is indexed at `docs/index.md`; `docs/project-context.md` is retained as legacy reference material, not as an instruction source.

## Policy

- Target PRs to `dev`. Before opening one, search open and closed PRs for duplicates, follow `.github/PULL_REQUEST_TEMPLATE.md`, and submit one real problem per PR. A human does not need to approve the diff first; the PR's proof is the gate (see "Proof of work" below).
- Do not force-push merely to retrigger CI or ask maintainers to bypass failed checks; fix failures and address or technically rebut review findings.
- Keep PRs to 50 changed files or fewer; CodeRabbit's free tier stops reviewing past 100, and smaller diffs get better reviews anyway. Split larger work into stacked PRs.
- Add durable boundary and failure logs for every new feature or flow using `log` for desktop Rust, `tracing` for `troupe-server`, or `src/renderer/lib/log-api.ts` for renderer code; never log secrets or credentials.

## Where things are

- Renderer and browser UI: `src/renderer/`; runtime-neutral contracts: `src/shared/`; desktop runtime and shared web/server implementation: `src-tauri/`.
- Cross-surface adapter coverage: `src/renderer/lib/__tests__/parity-checklist.test.ts`; web routes: `src-tauri/src/web/`; standalone composition: `src-tauri/src/server_main.rs`; desktop shared-live host: `src-tauri/src/remote/host.rs`.
- Splitting/slimming conventions and current refactor status: `docs/contribution-guide.md` (Size and splitting rules section).

## Conventions that differ from defaults

- Keep `src/shared/` limited to runtime-neutral contracts; renderer behavior belongs in `src/renderer/`, and native/backend behavior belongs in `src-tauri/`.
- Before implementing a feature or behavioral change, evaluate the Tauri desktop, desktop shared-live remote, standalone `troupe-server`, and browser/phone UI. Implement every applicable surface together rather than deferring parity to later manual checks. The Rune client counts as a surface (see "Rune migration").
- Put host-backed behavior in shared Rust services and expose equivalent Tauri and web transports through renderer facades. Add parity tests for both paths; if a capability is intentionally platform-only, gate it explicitly with `isTauriContext()` and test the unsupported state instead of relying on a throwing Tauri stub.
- Keep both renderer roots consistent when adding routes, providers, hooks, or user-visible behavior: `src/renderer/TauriApp.tsx` and `src/renderer/App.tsx`.
- Keep files under ~800 prod code lines. When one crosses that, split it: Rust single-file modules become `<name>/` dirs (`web/ws/` pattern — handlers by domain, `pub use` re-exports keep `crate::` paths), TS stores become domain slices (`acp-store/` pattern), large components become leaf components + hooks (`GitPanel`/`AppPreferences` pattern). Move code, never rewrite behavior.
- Put Rust unit tests in a sibling `<name>_tests.rs` or `<name>/tests.rs` — never an inline `#[cfg(test)] mod tests` tail inside the production file. Place new test mods as siblings of the module they test.
- Shared renderer IPC/test helpers are canonical: `lib/ipc/{tauri,http}.ts` for `invokeIpc`/`serverBase`, `lib/test-utils/` for `mockTerminal` and store factories. Do not re-define these locally in adapters or test files.
- After any component/module split, grep the extracted symbols for orphaned imports before committing — splits orphan their own consumers (observed twice: `useTerminals`, `CommandChip` went dead when #812 removed their importers).

## Known pitfalls

- Preserve live PTY sessions across project switches; do not kill or recreate them as navigation cleanup.

<!-- /bmad:context -->

## Integration branches

Some programs land on a long-lived integration branch and reach `dev` only when their owner says the program is done. Their unit PRs target the integration branch, or the PR below them in a stack, instead of `dev`. Never open, retarget or merge program work into `dev` before the owner says so.

| Branch | Holds | Extra instructions |
| --- | --- | --- |
| `feat/android` | The native Android app in `apps/android/` and the iOS spike | `apps/android/AGENTS.md` on that branch |
| `feat/crew` | Crew, built in Rune first | None beyond this file |
| `feat/composer-v3` | Composer redesign, Rune only; React keeps its composer until it is removed | The 1:1 parity rule and the parity matrix do not apply to the composer |

Every rule in this file that the table does not exempt applies on these branches too.

## Rune migration

Troupe is moving to Rune. The Rune client in `apps/rune/` replaces the React renderer on desktop, web and phone, and the Rune desktop app replaces the Tauri shell. Tauri will be removed: the `tauri` crate, `#[tauri::command]` handlers, `invoke` transports, `src/renderer/TauriApp.tsx` and eventually `src/renderer/` itself. `troupe-server` and the shared Rust services in `src-tauri/` stay. Until removal both clients ship.

### Every feature ships in Rune with 1:1 parity

- A new feature or a user-visible behavior change in the React/Tauri client is not done until the Rune client has it too, with 1:1 parity: the same states, copy, layout, keyboard shortcuts, and empty, loading and error states, on every surface the feature runs on.
- Land both halves in one PR. If the Rune half would push the PR past the 50-file limit, stack it as the next PR and link the two. The React PR does not merge before the Rune PR is open with its proof.
- If Rune does not have the surface the feature lives in yet (the screen, panel or dialog), port that surface first, in the same stack. A missing Rune surface is no longer a reason to skip parity.
- A bug fix covers both clients when the bug exists in both.
- Prove parity with the parity matrix (`tools/parity/README.md`). Add or update the surface in `tools/parity/surfaces/`, run `bun run parity:matrix --only <surface> --client rune-web --against react`, and put the result and the `pair.png` frames in the PR. Any remaining difference is listed in the PR with its reason.
- Views and app state live in `apps/rune/crates/app/`, base components in `apps/rune/crates/ui/`, pure client state in `apps/rune/crates/model/`, and the HTTP and socket transport in `apps/rune/crates/client/`.

### Tauri is frozen

- Rune talks only to `troupe-server` over HTTP, `/ws` and `/terminal/ws`. A capability reachable only through a Tauri `invoke` does not exist for Rune.
- Add no Tauri-only capability. New host behavior goes in a shared Rust service exposed through a `troupe-server` route or socket message. Do not add a `#[tauri::command]` without the matching server route, a new `isTauriContext()`-gated feature, a Tauri plugin, or a Tauri dependency.
- Tauri-specific code gets bug fixes only. When you touch an `invoke`-only path, move it behind a server route if the change is small enough to stay in scope.

### Shared contracts and checks

- Socket message types live in `crates/troupe-protocol/`, shared by `src-tauri/` and the Rune client. After changing them, run `TROUPE_PROTOCOL_BLESS=1 cargo test --manifest-path crates/troupe-protocol/Cargo.toml` and `node scripts/protocol/gen-ts.mjs` from the repository root and commit the schema and `src/shared/types/generated/protocol.ts`.
- Store edits under `src/renderer/` can fail the `Store vectors are current` check, which the Rune model replays. Port the behavior to `apps/rune/crates/model/`, re-record with `RECORD_VECTORS=1 bun run test tools/parity/vectors`, and re-record again after merging `dev`.
- Rune is pinned in `apps/rune/rune.pin` with local patches in `apps/rune/patches/`. Change the pin only through its tracking issue and keep `node scripts/rune/check-pin.mjs` passing.
- The file-size and sibling-test rules above apply to Rust in `apps/rune/` too.

## Proof of work

Agents, LLM contributors included, may open and merge PRs without a human approving the diff first. Proof replaces that approval. A PR without proof is not ready, whoever wrote it.

Every PR description has a `## Proof` section:

- **What changed for the user**, in one or two sentences, before any implementation detail.
- **Evidence for each behavior claim, from this branch.** The exact command and the part of its output that shows the claim, or a screenshot or recording of the real app. "It compiles", "tests should pass" and a sub-agent's summary are not proof.
- **A label on each claim.** Measured (you ran it and saw it), inferred (follows from something measured, and say what), or guess. An unlabeled claim counts as a guess.
- **Bug fixes show before and after.** The failing test, log or reproduction on the unfixed code, then the same check passing.
- **UI changes show both clients.** Screenshots or recordings of the React and Rune clients, plus the parity matrix result.
- **Performance claims show both numbers.** Baseline and after, from the same command on the same machine, and what limits the number.
- **Checks you did not run are named**, with the reason. Never claim a check you did not run.
- **Long or multi-phase work carries a decision trail.** One row per decision with what, why, an evidence pointer and the result, as a TSV with the header `ts phase decision why evidence result` (the format of the pstack `show-me-your-work` skill). Attach it to the PR, and commit it only for a large port or migration.

Prefer checks a reviewer can rerun. Commit the test or script that proves the behavior instead of describing a one-off manual check.

An agent may squash-merge its own PR once required CI checks pass, CodeRabbit and Claude review findings are fixed or rebutted with a concrete reason, and the proof section is complete. A failing non-required check unrelated to the change does not block; name it in the PR.

CodeRabbit reviews PRs into `dev` and into the integration branches (`base_branches` in `.coderabbit.yaml`). It also reads this file and every nested `AGENTS.md` as review guidelines, so a rule written here is a rule it checks. The repository is on CodeRabbit's free open-source plan, which rate-limits reviews. A `Review skipped` or `Review limit reached` comment is not a review: wait, then comment `@coderabbitai review` on one PR at a time.

These still need a human: release tags and publishing, deploys, signing keys and secrets, force-pushing `dev` or another shared branch, deleting user data or branches others use, and product or UX calls no experiment can settle.

## Design system

Renderer UI rules: `DESIGN.md` (entry) and `docs/design/` (topics). Use semantic tokens and listed variants only. Never Tailwind palette primitives (`bg-red-500`, `text-white`, `bg-black/50`). `Button` has no `primary` variant (`default` is the fill). `ConfirmDialog` uses `danger`, not `destructive`.
