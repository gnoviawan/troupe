# Bombadil exploration harness

Local property-based UI exploration harness for Troupe using `@antithesishq/bombadil` 0.8.0 against a seeded `troupe-server`. It drives either the React web client (`/`) or the Rune web client (`/rune/`) and records normalized `UiState` snapshots on every step.

## Quick start

```sh
# Explore the React web client for 3 minutes on port 8196
bun tools/bombadil/run.ts --client react --minutes 3 --port 8196 --out /tmp/bombadil-react

# Explore the Rune web client for 3 minutes on port 8196 (requires a built troupe-web bundle)
bun tools/bombadil/run.ts --client rune --minutes 3 --port 8196 \
  --rune-web-dir /path/to/troupe-web --out /tmp/bombadil-rune

# Explore Rune at 110% interface zoom
bun tools/bombadil/run.ts --client rune --minutes 5 --port 8196 --zoom 1.1 \
  --rune-web-dir /path/to/troupe-web --out /tmp/bombadil-rune-110

# Convert a trace.jsonl dump into normalized states.jsonl
bun tools/bombadil/states.ts /tmp/bombadil-rune/trace.jsonl /tmp/bombadil-rune/states.jsonl

# Run the Bombadil harness unit tests
bun run test tools/bombadil
```

Package scripts:

- `bun run bombadil:run -- --client react --minutes 3 --port 8196`
- `bun run bombadil:states -- /tmp/bombadil-rune/trace.jsonl`

Use `--first-action "button:Report a bug"` with `run.ts` to force the first exploration action after boot.

Each run uses a random web token. To replay a recorded binary trace against the same client and a server seeded with a known token (`run.ts --token <tok>` or `seed.ts --token <tok>`):

```sh
bunx bombadil browser test --reproduce /tmp/bombadil-rune/trace.bin \
  "http://127.0.0.1:8196/rune/#token=<tok>" \
  tools/bombadil/troupe.bombadil.ts --headless --no-sandbox
```

## Outputs

Each `run.ts` invocation writes six files into `--out`, and refuses an `--out` that already holds any of them:

- `trace.bin` — raw Bombadil binary trace with embedded screenshots.
- `trace.jsonl` — JSON-lines dump from `bombadil trace --json trace.bin`.
- `states.jsonl` — one normalized `UiState` record per line with `index`, `timestamp`, `fingerprint`, `action`, and `violations`, plus `escapeProbe` on the state an Escape probe produced.
- `escape-observations.jsonl` — one line per Escape probe: `client`, `dialog`, `outcome` (`closed`, `open`, `unrecorded`), `reason` for unrecorded, `presses`, `focusTag`, `focusRole`, `focusName`, `elapsedMs` and `removed` per press.
- `server.log` — `troupe-server` stdout/stderr captured for the run.
- `bombadil.log` — Bombadil's own stdout/stderr, which says why a run ended early.

## Architecture

- `ui-state.ts` — `UiState` contract (`client`, `route`, `dialog`, `controls`, `focus`) and deterministic `fingerprint(state)` shared with downstream graph diffing (Q4) and differential replay (Q5).
- `snapshot.ts` — the single boundary parser for both clients (`[data-rune-a11y]` mirror for Rune, accessible DOM for React) and the only place where accessible names, routes, and control states are normalized (for example stripping React's `(active)` suffix into `state.selected = true`).
- `troupe.bombadil.ts` — Bombadil specification:
  - Seeds `termul.deviceId` and `termul.webAuthToken` directly on `/` (React) or `/rune/` (Rune) before exploration.
  - Mixes named mirror/DOM activations (`pressByName(role, name)`) with Bombadil's default coordinate clicks, typing, scrolling, and the Escape probe. When keyboard focus is in an embedded frame (the FigCraft canvas iframe), `pressByName` moves it the way a pointer press would: to Rune's canvas, or to the pressed React control.
  - Named presses are scoped: with a popup menu open (`role="menu"`), only that menu's items, first the ones not pressed yet in the run; otherwise, with a dialog open, only the dialog's controls. On Rune, default clicks, typing and scrolling pause while a menu is open, because mirror bounds and the drawn canvas disagree at zoom other than 1.0 and a coordinate click meant for an item dismisses the menu.
  - Records `snapshotUi` on every state as the `uiState` extractor.
  - Excludes the Report a bug dialog's Submit button from every action (see Safety guards).
  - Properties: `loadingNeverStuck` (a loading notice is gone within 20 s: a status or busy node naming loading, a `Loading…` or `Connecting…` line, React's agent startup overlay `Starting <agent>…` or Rune's `Starting canvas…`), `chatRouteHasComposer` (only on `#/c/:chat` with no dialog and no non-chat tab active; exempt while a popup menu is open only when the composer is in the page under `aria-hidden="true"`, as a modal Radix menu leaves it), plus Bombadil's `noConsoleErrors`, `noUncaughtExceptions`, and `noUnhandledPromiseRejections`.
- `escape-probe.ts` and `escape-dom.ts` — the Escape probe action, what it reads from the page, and its outcome (`escapeProbeOutcome`). Escape is an observation, not a property; see below.
- `seed.ts` — seeds a running `troupe-server` using `tools/parity/world.ts` from this checkout (four projects, git repo changes in `alpha`, scripted agent chat, `--zoom`, `--profile`).
- `run.ts` — single local entrypoint managing server startup, guards, seeding, Bombadil execution, trace export, and cleanup.
- `states.ts` — converts `trace.jsonl` into `states.jsonl` and `escape-observations.jsonl`, skipping truncated lines cleanly.

## The Escape probe

Whether a dialog closes on Escape is a product fact the audit reports and compares across clients. It is not a pass/fail property: no Escape outcome is a violation, and none changes the exit code.

With a dialog open, every Escape goes through one custom action, `escapeProbe`; Bombadil's own Escape key presses are dropped while a dialog is open. The probe records raw facts only: the ordered dialog stack (names) and count before and after each press, where keyboard focus is (`focusTag`, `focusRole`, `focusName`), elapsed milliseconds, the layers a press removed, and a `seq` that counts up per probe in the tab (kept in session storage, so it survives reloads). The record goes to `window.__bombadilEscapeProbe`, rides on every state as the `escapeProbe` snapshot, and `states.ts` turns each probe into a line of `escape-observations.jsonl`. Run summaries print per-dialog counts:

```
rune: 135 states, 0 violations (0 known, 0 unknown), escape: Preferences 2 closed/1 open/0 unrecorded; Shortcut Menu 2 closed/0 open/0 unrecorded, trace /tmp/.../trace.bin
```

- The probe presses Escape once and watches 2 s. It presses again, at most three presses, only when the press visibly removed a layer of the topmost dialog and left that dialog on top: a text field's value went from non-empty to empty (a field that only lost focus keeps its value), an expanded combobox, menu or listbox inside the dialog collapsed or disappeared (or one portaled out of it that held keyboard focus, or a Rune popup menu), or a `data-recording="true"` recorder stopped. Rune edits its focused field in a hidden textarea outside the mirror; it counts as the dialog's field when no mirrored control outside the dialog has its name.
- `closed` only when the target dialog (the topmost before the first press) is absent from the stack after the last press and the count dropped. A swap, a dialog opened on top, or a lower dialog closing is `open`.
- `unrecorded` when there is no record, a record from an earlier probe (`seq` not above the last one seen), a record the state caught mid-probe, a press the 4 s budget cut, or a key that could not be delivered (focus in a cross-origin frame). Never `closed`.
- Bombadil 0.8.0 takes the next state 5 s after a custom action starts, even while it still runs (measured with a custom action that sleeps 8 s), so the probe ends within a 4 s budget. A newer probe supersedes an older one still running: the older stops pressing and publishing.
- A focused element is named only by `aria-label` or `aria-labelledby`, and only when it is a control. Text fields, editable content (the React composer) and non-control containers are recorded with `focusName: null`, so a record never holds typed text. A same-origin frame with focus gets the key inside it, as a real key would.

### Product Escape findings

Rounds 1-3 of this harness found these Escape behaviours. They are candidate issues for the operator (Q6), not classified by any code. Receipts are under `~/.claude/orchestrate/troupe-rune/receipts/`.

1. React `Agent launcher` with keyboard focus outside it stays open: the launcher (`src/renderer/components/workspace/PaneContent.tsx:651-668`) closes only on an Escape that starts inside it, and opening it from an outside button such as `New chat in gamma` leaves focus on that button (`q2-fix3/r1-react` probes 34 and 197; `v3-2285/local/out/c-react5` state 244, focus on body; `q2-fix4/live1-react` state 91).
2. React `Shortcut Menu` with focus on a shortcut recorder that is not recording stays open: its Escape handler returns whenever focus is inside any recorder (`src/renderer/components/TitleBarShortcutsPopover.tsx:102-110`), and cancelling a recording with Escape leaves focus there (`q2-fix3/r3-react` probes 119, 120, 163, 216; `v3-2285/local/out/c-react5` state 556; `q2-fix4/live1-react` states 79, 135, 355).
3. Rune `Preferences` with focus on the Rune canvas stays open, where it usually closes (seen 4x in round 3: `v3-2285/local/out/lane1-q2` states 95 and 177, `v3-2285/modal/runs/lane3` state 79, `v3-2285/modal/runs/lane4` state 302; again in `q2-fix4/live1-rune` state 101).
4. Rune `Preferences` with focus in a Rune text field (the composer behind it, which keeps focus when Preferences opens, or its own search field): the first Escape only blurs the field (`q2-fix3/superseded/f48b7fc10-final-rune` probe 166; triage `q2-fix3/triage/rune-prefs-composer` against `react-prefs-composer`, where React's settings window takes focus and closes on the first Escape).
5. Rune `Agent launcher` with focus in its Message field ignores Escape; with focus on the canvas it closes (`q2-fix3/r3-rune` probe 180; `q2-fix3/r4-rune` probes 61, 70, 116).
6. Rune with DOM focus on the page body ignores Escape where React closes (triage `q2-fix3/triage/rune-selector-body-focus`).
7. Rune with the canvas tab open: the FigCraft iframe stays over the Agent launcher and the Agent and model selector instead of moving offscreen (`apps/rune/crates/app/src/canvas_web.rs:1-8` says it should), hides them and keeps focus, so Escape goes into the iframe (triage `q2-fix3/triage/rune-canvas-iframe`, screenshot `3-selector.png`).
8. Rune `Preferences`, Keyboard shortcuts page: pressing a shortcut row starts recording (`Press keys…` on screen) and the first Escape cancels it, as in React, but Rune's mirror keeps the row unchanged, so the recorder layer is not visible to the probe (triage `q2-fix3/triage/rune-prefs-recorder`).
9. `Report a bug` refuses to close while a draft or a submission is in flight (`src/renderer/components/bug-report/ReportBugDialog.tsx:89,331`). Intended (`q2-fix3/r3-react` probes 435 and 441).

## Safety guards

- **Port range**: `run.ts` and the `seed.ts` CLI share one validator (`ports.ts`) and refuse any port outside `8190–8199`, so neither can reach a live server on port `8080`.
- **No GitHub credentials**: `run.ts` always gives the server a fresh empty `GH_CONFIG_DIR` and blank `GH_TOKEN`, `GITHUB_TOKEN`, `GH_ENTERPRISE_TOKEN` and `GITHUB_ENTERPRISE_TOKEN`. A caller-set `GH_CONFIG_DIR` is refused, never passed through. Before any server starts it runs an offline check and refuses when `hosts.yml` exists in that directory, when `gh auth token` exits 0, or when `gh auth token` does not finish within 5 s. The check runs `gh` as the server would: found on the server's `PATH`, or on execvp's default `/bin:/usr/bin` when `PATH` is unset, and without `GH_HOST`, which the server never gets. When `gh` is not found, the server cannot file issues (it files bug reports only through `gh`), so `run.ts` proceeds and logs `gh not on PATH: server cannot file issues`.
- **Clean server environment**: inherited `TROUPE_*` / `TERMUL_*` variables and `GH_HOST` are stripped; only the ones `run.ts` sets reach the server. The server runs from its temporary state dir, so agents it spawns never write into the checkout, and it gets the caller's `SHELL` or `/bin/bash`: with no `SHELL` (a bare container) it cannot spawn the scripted agent.
- **Own server only**: each run uses a random web token, and seeding fails as soon as the spawned server exits, so a run that lost a port race cannot seed another lane's server.
- **Report a bug Submit exclusion**: named presses never press `Submit report` / `Submitting…` (or any `Submit` inside the Report a bug dialog). On Rune every Bombadil default click is dropped while the Report a bug dialog is open, because the mirror bounds and the drawn canvas disagree at zoom other than 1.0; named presses still exercise the dialog. On React default clicks on Submit (by name or within 2 px of its box) are dropped. Enter and Space are never sent inside the dialog.
- **PID-only cleanup**: `run.ts` stops only the `troupe-server` it spawned, by PID, and checks it has not already exited before signalling it. On Linux it first collects the server's descendants from `/proc` (agents the server spawned, such as `npx <agent> --acp`, can outlive it and keep writing into its state dir) and stops those by PID after the server. On `SIGINT`, `SIGTERM` or `SIGHUP` it stops Bombadil and then the server and removes the temporary state (during seeding it stops the server at once, so seeding fails fast); a second signal SIGKILLs Bombadil and cleans up at once.
- **Trace read in full**: a `bombadil trace --json` dump that exits non-zero counts as not dumped, even when it printed complete lines first; its partial output stays in `trace.jsonl` for inspection.

## Known violations

A violation is known only when it is one of the console errors below. Every other violation is unknown, and `run.ts` exits 2 when any unknown violation remains. When Bombadil reports a violation (its exit 2), `run.ts` exits 0 only if the trace was read in full, violations were parsed, and every one is known; a failed trace dump, a trace line that is not JSON, or a violation on a row without a `UiState` keeps exit 2. Run summaries print counts for every kind:

```
react: 383 states, 9 violations (9 known, 0 unknown; noConsoleErrors 9/9 known), escape: Agent launcher 1 closed/1 open/0 unrecorded; ..., trace /tmp/.../trace.bin
```

Lane 2 passes when the unknown count is 0.

### Known React web client console errors

During exploration of the seeded React web client, `noConsoleErrors` may report these known pre-existing errors (recorded in the 2026-11-30 trial report):

1. `Failed to load terminal layout: Key not found: terminals/<project>` — `loadPersistedTerminals` (`src/renderer/hooks/useTerminalAutoSave.ts`) checks for `FILE_NOT_FOUND`, whereas the web persistence API returns `KEY_NOT_FOUND` on the first open of a project with no saved terminal layout.
2. `Failed to fetch branches: Error: fatal: not a git repository (or any of the parent directories): .git` and `Failed to fetch stashes: Error: fatal: not a git repository (or any of the parent directories): .git` — `git-status-store.ts` logs console errors when switching to the seeded non-git projects (`beta`, `gamma`, `delta`).


A `noConsoleErrors` violation is known only when every captured console entry has a string message matching one of the two patterns above. Empty, mixed, or malformed (non-string) captures are unknown. The browser specification uses a `.bombadil.ts` suffix so the repository Bun runner does not discover it as a unit test.

## Unit fixtures

- `react-alpha-chat.dom` and `rune-alpha-chat.dom` are real captures of the seeded alpha chat route. The tests assert their literal `UiState` and pin the literal cross-client diff: 23 React-only and 5 Rune-only `{role, name}` pairs, three shared pairs with different counts, and different fingerprints (`78f6ae68787480dc` and `254e7257d00c1a80`). That diff is the audit signal; a change to normalization in `snapshot.ts` changes it. The React capture also checks that the composer with typed text is recorded without a name, and, with a menu added, the `chatRouteHasComposer` menu exemption.
- `react-normalization-minimal.dom` and `rune-normalization-minimal.dom` are hand-minimized, not captures. They only check that normalization lines both clients up.
- `react-escape-probes.trace.jsonl` and `rune-escape-probes.trace.jsonl` are trimmed rows (`uiState` and `escapeProbe` snapshots only) of the round-4 live runs (`receipts/q2-fix4/live1-react` states 15-16, 78-79, 90-91, 329-330; `live1-rune` states 5-6, 100-101). The tests assert literal outcomes from these real probe records, and build the swap, stack-growth and stale cases from them.
