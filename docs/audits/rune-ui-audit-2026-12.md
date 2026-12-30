# Rune UI audit, December 2026

Scope: Rune web client (`troupe-web` wasm build) at `e7827efab` (`dev`), desktop profile 1280×800 with a mouse, dark theme. Seeded parity world (`tools/parity/world.ts`). Standards: `emil-ui-review` and `emil-design-foundations` only; the React client was not used as a reference.

Deep audit: shell frame, sidebar rail, tab bar, chat and composer, toasts, palette, dialogs, settings and project settings. Pattern sweep (code only): every other screen in `apps/rune/crates/{ui,app}`. Not covered: phone layout, Rune desktop native, light theme.

Method: a static code sweep produced hypotheses, then three live QA passes (shell, chat, settings) confirmed or refuted them in a browser, reading the computed canvas cursor, diffing hover and press pixels, and recording frames. Each finding below is labelled **measured** (seen live) or **code** (read from source only). Per-area detail and screenshots live in [`rune-ui-audit-2026-12/`](rune-ui-audit-2026-12/): `shell/findings.md`, `chat/findings.md`, `settings/findings.md`.

Paths below are relative to `apps/rune/crates/`. Rune toolkit sources are in the pinned checkout (`~/.cargo/git/checkouts/rune-*/413bddc/crates/rune/src`).

## Fix status (branch `fix/rune-ui-audit`)

Out of scope by decision: S11 (rail collapse animation) and S13 (composer grows on focus). Verified live in three QA rounds on the rebuilt web client; the round reports are in `rune-ui-audit-2026-12/verify/{shell,chat,settings,round2,round3}/findings.md`.

| Finding | Status | Live check |
|---|---|---|
| B1 pointer cursor | Fixed: `pointer_look` in the root build; pane, launcher and viewer backdrops show the arrow, the composer row the I-beam, the online connection lamp the arrow (the lamp has since left with the Remote access redesign) | pointer on ~60 controls, `auto` on blank areas |
| B2 toasts | Fixed: one 16 px inset, clear of the tool strip, above a docked composer | toast at x 864–1220, 16 px from the bottom |
| B3 tab switch fade | Fixed: the commit that swaps a pane's tab, the side panel view or the project lands with `instant_changes` | new body whole in the first changed frame (was 130–270 ms) |
| B4 close targets | Fixed: shared ghost close button (dialog 32 px, modal, sheet and toast 28 px, tab close 24 px) with hover, press and Tab | measured sizes, hover and press deltas |
| S1, S14 press and hover | Fixed in base builders, rail, tool strip, tabs, composer Add, selector chips, question rows, ghost and menu washes | press delta 11–13/255 where it was 0 |
| S2 focus ring | Fixed: `cx.focus_ring` at the root, settings nav padding | grey ring ~4:1, not clipped |
| S3–S9 settings | Fixed, see below for the copy left as is. S7's Remote access part is left to the Remote access redesign that landed on `dev` meanwhile (#3003–#3019) | QA settings round |
| S10 rail toggle | Fixed: the toggle stays in the rail header, footer order stable | toggle at (204,8) and (14,8) |
| S12 question focus | Fixed: the card takes focus on appear unless focus is outside the chat | Escape and arrows work at once |
| S15–S17 | Fixed: spinner and icon swap read reduced motion, thought swap fades only, tabular figures, 0.3 s rolling text, constant weights | unit tests |
| S18 phone buttons | Fixed in code (press, focus, ring); phone not QA'd | unit tests |
| Nits | N1, N2, N4, N7, N8, N9, N11, N12, N13 fixed | |

Not changed, with reason:
- N3 tab overflow: the strip already has an edge fade (`ui/src/workspace/tab_scroll.rs`).
- N5 shortcuts glyph: it is the keyboard icon generated from the shared icon set.
- N6 tooltip over the tool strip: tooltips float over content and stay inside the window by design.
- N10 composer popovers 4 px over the card border: the anchor API can't take its x from the chip and its y from the card.
- N14 control heights: rail rows and selector heights match the React client and its layout tests.
- Copy pinned to the React client by tests (`the_app_index_is_reacts`, `option_lines_keep_reacts_words`, `tools/parity/surfaces/settings.ts`): "termul-server" and "Troupe Comu" in the settings search index and palette, lowercase "signed out", the custom agent dialog's Title Case. These need the same change in both clients.
- The classic-client switch on both About and Experimental: kept on purpose as the way out of an experimental client.

## Verdict: Blocked

Two root causes produce most of what feels broken. **(1)** The app never turns on Rune's pressable cursor, so nothing shows a hand. **(2)** Rune fades every element that mounts or unmounts by default, and the app doesn't opt out, so the tab body cross-fades on every switch. Both are fixed once at the root. After those come the toast layer bug and a set of base components without press states or with tiny close targets.

## Summary

| # | Severity | Area | Finding | Evidence |
|---|---|---|---|---|
| B1 | Blocking | Global | No pointer cursor on any clickable | measured |
| B2 | Blocking | Overlays | Toasts clipped 4 px past the viewport corner, covering Send and tool strip | measured |
| B3 | Blocking | Tab bar | Whole tab body cross-fades on every tab switch, also under reduced motion | measured |
| B4 | Blocking | Overlays, tab bar | Close targets 14–20 px with no hover or press; dialog ✕ not keyboard reachable | measured |
| S1 | Should fix | Base components | No pressed state on rail rows, tool strip, tabs, panel icon buttons, composer Add | measured |
| S2 | Should fix | Global | Default focus ring is ~2:1 contrast blue, not the theme ring | measured |
| S3 | Should fix | Settings | No hover on steppers, selects, filter chips, search results | measured |
| S4 | Should fix | Settings | "Change theme" closes Settings and opens the picker top-left | measured |
| S5 | Should fix | Settings | Scroll position carries between settings pages | measured |
| S6 | Should fix | Settings | Sub-agents "Add profile" saves at once and opens the editor off-screen | measured |
| S7 | Should fix | Settings | Button hierarchy inconsistent across pages | measured |
| S8 | Should fix | Settings | About "Advanced" row misaligned | measured |
| S9 | Should fix | Settings | Copy: internal names, duplicates, Title Case, dead-end Browser page | measured |
| S10 | Should fix | Rail | Collapse button jumps from rail header to tab bar; footer order reverses | measured |
| S11 | Should fix | Rail | Rail collapse/expand animates ~0.5 s, also on Ctrl+B | measured |
| S12 | Should fix | Chat | Question card doesn't take focus; its key hints do nothing until clicked | measured |
| S13 | Should fix | Composer | Composer grows ~45 px instantly on focus | measured |
| S14 | Should fix | Chat | Several hover washes barely visible (7–8/255) | measured |
| S15 | Should fix | Motion | Spinners and thought/status swap: reduced motion gated inconsistently | code |
| S16 | Should fix | Composer | Live numbers without tabular figures; 400 ms RollingText | code |
| S17 | Should fix | Git, GitHub | Font weight changes with selected state | code |
| S18 | Should fix | Phone base | Phone icon buttons and sheet rows hover-only (out of scope, flagged) | code |
| N1–N14 | Nit | Various | See Nits | mixed |

## Blocking

### B1. No pointer cursor on any clickable

- **Observed (measured):** `getComputedStyle(canvas[data-rune-canvas]).cursor` reads `auto` over rail rows and their actions, rail footer, tabs, tab close, tab-bar `+`, tool strip, menu items, composer Add, agent selector, Send, connectors, permission Allow/Reject, question options, form buttons, toast close, dialog buttons, and every settings control. Text fields read `text`. Only the chat lightbox buttons read `pointer` and the image thumbnail `zoom-in`.
- **Cause:** Rune's `cx.press_cursor(Cursor)` sets the cursor for every `on_press` element and is "off by default" (`runtime/cx.rs:413`). `app/src/view.rs:140-155` (root build) never calls it, nor `cx.disabled_cursor`. About 1000 `on_press` sites are affected. 11 elements opt in one by one with `.cursor(Cursor::Pointer)` (`ui/src/git/hunk.rs:222`, `ui/src/chat/playable.rs:134,171,207,290`, `ui/src/editor/view.rs:562,596`, `ui/src/editor/outline.rs:487`, `ui/src/chat/lightbox.rs:44`, `app/src/terminal_view.rs:51`), so neighbouring controls disagree.
- **Rule:** hover confirms affordance with a cursor change (Foundations › Interaction 1).
- **Fix:** in the root build call `cx.press_cursor(Cursor::Pointer)` and `cx.disabled_cursor(Cursor::NotAllowed)` (or `Default`) on every run, then remove the 11 one-off `.cursor(Pointer)` calls.

### B2. Toasts sit past the viewport corner and cover the composer

- **Observed (measured):** in a 1280×800 viewport the toaster region spans x 928→1284, y 709→804 (error toast) or 729/731→804 (copy and "Publish branch" toasts): 4 px *outside* the right and bottom edges, so the card's right and bottom borders and corners are clipped. The toast covers the agent selector, the lower half of Send, the Connectors chip and the tool strip's bottom icons (Switch host, QR, status). Screenshots: `chat/08-toast-zoom.png`, `chat/10-toast-zoom.png`, `shell/40-publish-toast.png`.
- **Cause (code):** two layers both keyed `toaster-layer` stack offsets. `app/src/view.rs:285-290` pins a row at `pin(None, None, Some(16.0), Some(16.0))`; inside it `ui/src/overlay/toast.rs:372` builds a `col().key("toaster-layer").absolute(0.0, 0.0).w_full().h_full()…padding(20.0)`. The measured −4 px matches 16 − 20; that link is inferred.
- **Rule:** overlays stay inside the viewport and off primary controls (UI review › overlay placement).
- **Fix:** keep one placement mechanism and one offset constant. Inset the region past the 44 px tool strip and above the docked composer.

### B3. Every tab switch cross-fades the whole tab body

- **Observed (measured):** a 30 fps recording (`shell/tab-switch.webm`, `shell/tab-switch-frames-30-52.png`) shows the outgoing body fading out over ~270 ms while the incoming one fades in over ~200 ms, ghosted over each other. With `prefers-reduced-motion: reduce` it still fades (~170 ms out, ~150 ms in).
- **Cause (code):** Rune gives every element a default `Transition::opacity()`, a 0.3 s enter and 0.24 s exit, whenever it mounts or unmounts in an animated commit such as `on_press` (`el/motion.rs:411-424`). The tab body built in `ui/src/workspace/view.rs:371-381` sets no transition, so the tab content swap takes the default. The tab press handler doesn't call `tx.instant()`.
- **Rule:** no animation on high-frequency actions; tab switching is one of the most frequent actions in the app (UI review › escalation triggers).
- **Fix:** mark the tab content `instant_changes()` (or `.transition(Transition::none())` on the swapped child, as `ui/src/workspace/chrome.rs:340` does for the live edge), or call `tx.instant()` in the tab press handler. Rune's own docs suggest that an app whose rule is "nothing fades in" set `instant_entrances()` once on its root and each overlay. Decide that rule app-wide, because the same default fade likely touches other swaps (panels, pages, list rows) that were not individually recorded.

### B4. Close targets are tiny, give no feedback, and one isn't keyboard reachable

| Control | Size | Hover | Press | Focus | Source |
|---|---|---|---|---|---|
| Dialog ✕ | 16×16, opacity 0.7 | none | none | not in Tab order (Tab cycles Title → … → Submit → Title) | `ui/src/overlay/dialog.rs:141-151` |
| Modal ✕ | 14×14 | none | none | not focusable | `ui/src/overlay/modal.rs:67-74` (code) |
| Toast close | 20×20 | none | none | focusable, no ring | `ui/src/overlay/toast.rs:357-368` |
| Tab close | 16×16 | none on the X itself | none | focusable only on the active tab | `ui/src/workspace/chrome.rs:239-258` |

- **Measured:** sizes from the a11y mirror. Hover and press pixel diff is 0 on Dialog ✕, Toast close and Tab close; the cursor is `auto` on all of them. Escape does close dialogs.
- **Rule:** 44×44 hit area minimum, plus hover and pressed states (Foundations › Interaction 3, 7).
- **Fix:** build them with the ghost icon `Button` (as the lightbox does: 44×44, hover wash, pointer), or keep the glyph size and pad the hit area. Make the dialog ✕ focusable.

## Should fix

### S1. Base builders without a pressed state
- **Measured:** pixel change from hover to mouse-down is 0 on rail rows, rail footer icons, tool strip buttons, tabs, composer "Add to chat", ghost "Reject" and the message Copy icon. Allow and Cancel turn do respond.
- **Code:** hover set, no `.press*` in `ui/src/shell/rail.rs:32-55` (`row_shell`) and `:198` (`rail_button`), `ui/src/shell/parts.rs:114-127` (`tool_button_toned`), `ui/src/base/panel_styles.rs:168` (`quiet_icon_button`, plus `panel_icon_button` and `panel_icon_toggle`), the tab in `ui/src/workspace/chrome.rs:~300-335`, `ui/src/git/hunk.rs:197`. Composer Add has neither hover nor press (`ui/src/composer/view.rs:420-428`, phone variant `:405-412`).
- **Fix:** add a press state to these six builders; most rail, panel and tool strip clickables inherit it.

### S2. Focus ring falls back to a low-contrast system blue
- **Measured:** the ring on composer controls and the first settings nav row is RGB (11,72,139) on (22,23,24), about 2:1, below the 3:1 non-text floor. Its top edge is clipped on the first settings nav row. Sidebar rows use the grey themed ring and look right.
- **Code:** 137 `.focusable(true)` against 67 `.focus_ring(...)`. The rest fall back to Rune's default because the root never calls `cx.focus_ring(width, offset, color)`. None in `ui/src/composer` or `ui/src/chat` except `chat/lightbox.rs:47`.
- **Fix:** call `cx.focus_ring(2.0, 2.0, t.colors.focus_ring)` once in the root build; give the settings nav scroll area room for the ring.

### S3. Settings controls without hover
- **Measured:** no hover on the stepper ±, select triggers, the Skills All/Global/Project chips, settings search results, and the "Sign in" link on Remote access.
- **Code:** `ui/src/settings/mod.rs:165-181` and `:384-393`, `ui/src/overlay/select.rs:~150`, `app/src/settings_search.rs:205-208`.

### S4. "Change theme" leaves Settings
- **Measured:** the button closes Settings and opens the theme picker at the top left, far from the button. Escape then lands in the chat, not back in Settings.
- **Code:** `app/src/settings_pages.rs:147-155` calls `s.close_settings()` then `s.open_theme_picker()`.
- **Fix:** anchor the picker to the button inside Settings, or return to Settings on dismiss.

### S5. Scroll position carries between settings pages
- **Measured:** scroll Sub-agents to the bottom, open MCP servers: its title opens at y = −417.
- **Code:** `app/src/settings_view.rs:566-567`; `pick_page` at `:105-127` doesn't reset scroll.

### S6. Sub-agents "Add profile" commits immediately and opens off-screen
- **Measured:** each click saves a profile and opens its editor below the visible list. The QA pass created four stray profiles this way.
- **Code:** `app/src/settings_subagents.rs:453-457`.
- **Fix:** open a draft (save on confirm) and scroll the editor into view.

### S7. Button hierarchy inconsistent in settings
- **Measured:** Sub-agents "Add profile" is primary while every other "Add" is secondary. Remote access offers 3–4 entry points to one GitHub sign-in. Cancel is styled three different ways. Confirm dialogs blur the backdrop; regular dialogs don't.
- **Code:** `app/src/settings_profiles.rs:352`, `app/src/settings_mcp_dialog.rs:539`, `app/src/settings_accounts_dialogs.rs:965`.

### S8. About "Advanced" row misaligned
- **Measured:** the label sits at x = 552 and the bar is shrunken, out of line with sibling rows.
- **Code (cause inferred):** nested `split_row`, `app/src/settings_server.rs:427`, `app/src/settings_pages.rs:529-536`.

### S9. Settings copy
- **Measured:** "termul-server" shown to users (`app/src/settings_about.rs:157`); the classic-client block duplicated on About and Experimental; "Terminal · Terminal" in search results (`app/src/settings_search.rs:185`); "Troupe Comu" and `comu_*` jargon (`app/src/settings_comu.rs:197`); Title Case in the custom-agent dialog (`app/src/settings_agents_custom.rs:301`); the Browser page is a red alert with no next step; "signed out" and "Signed out" both appear (source not found).
- **Rule:** name things by the user's mental model, sentence case, empty and error states give a next step (Foundations › IA 3, 5; Copywriting 5).

### S10. Rail collapse moves the collapse button
- **Measured:** expanded, the collapse button sits in the rail header at (218, 22); collapsed, it jumps to the tab bar at (79, 22), and the rail footer icon order reverses. Screenshot `shell/14-rail-collapsed.png`. Source not located.
- **Fix:** keep the toggle at one stable spot so repeated toggling doesn't need re-aiming.

### S11. Rail collapse/expand animates ~0.5 s, including on Ctrl+B
- **Measured (medium confidence):** ~0.5–0.67 s from a screen recording, which may inflate it. Source not precisely located in `app/src/rail_view/`.
- **Rule:** 100–300 ms; no animation on a keyboard shortcut (UI review › escalation triggers).

### S12. Agent question card doesn't take focus
- **Measured:** the card shows "↑↓ move, 1–2 pick, esc close", but Escape right after it appears does nothing (twice) until an option is clicked.
- **Code:** keys are read only when focus is inside the card (`ui/src/chat/elicitation_questions.rs:210-225`); nothing focuses it on mount (only arrow, minimize and resume call `tx.focus`, `:255,351,411,500`). `ui/src/chat/approvals.rs:417-427` follows the same pattern (not tested).

### S13. Composer grows ~45 px instantly on focus
- **Measured:** unfocused it's one row (top y = 688); on click it becomes two (top y ≈ 643) and the placeholder jumps ~40 px with no transition.
- **Code:** intentional fold, `app/src/composer.rs:111`, `app/src/composer_fold.rs:73`. Kept as should-fix: an abrupt layout shift on a very frequent action. Either keep the height stable or ease the growth.

### S14. Barely visible hover washes
- **Measured:** max channel delta on hover is 7–8/255 for Reject, question options, question Minimize and Cancel, and form Cancel and Decline; menu item hover peaks at 13/255.

### S15. Reduced motion handled inconsistently
- **Code:** `ui/src/base/spinner.rs:76-78` only stops on its `still` argument and ~40 callers pass `false`. `ui/src/chat/thought.rs:98-102` (8 px offset plus blur on every status change) and `ui/src/base/icon_swap.rs:18` have no reduced-motion branch.
- **Measured nuance:** with reduced motion emulated, the rail spinner and composer beam did stop, so Rune's runtime likely damps some of these; the other sites weren't tested. B3 shows default fades still run (shorter) under reduced motion.

### S16. Composer numbers: tabular figures and a 400 ms tween
- **Code (not observable in the seeded world):** token and percent readouts lack tabular figures (`ui/src/composer/controls.rs:285`, `ui/src/composer/account_chip.rs:134`, `ui/src/composer/selector/rows.rs:491`, the updater percent toast in `ui/src/overlay/toast.rs`). `RollingText.duration(0.4)` at `ui/src/composer/controls.rs:287-291` is over 300 ms (it is reduced-motion gated).

### S17. Font weight changes with state
- **Code:** `app/src/github_item_view.rs:418` (500 vs 400) and `app/src/git_history_view.rs:156` (HEAD row). Weight changes reflow text (Foundations › Typography 10).

### S18. Phone icon buttons are hover-only (out of scope, flagged)
- **Code:** `ui/src/mobile/mod.rs:17-28` (`icon_button`) and `:96-115` (`sheet_row_icon`) have only `.hover`, no press, focus or ring: sticky hover and no tap feedback on touch, ~20 call sites. Verify in the phone pass.

## Nits

- N1. Toast lifetime: error toasts live ~4.4 s including fades, short for a long error message; `app/src/notes.rs:349` sets 2 s. Pause-on-hover works (measured).
- N2. Toast entrance fade-and-rise ~400 ms, slightly over budget (measured).
- N3. Tab overflow has no edge fade or scroll affordance; the first tab is hard-clipped (measured).
- N4. Project menu: destructive "Delete" sits directly under "Archive" with no separator (measured).
- N5. The "Keyboard shortcuts" rail button uses a robot glyph; rail footer icons are low contrast (measured).
- N6. "New tab" tooltip spills over the tool strip (measured).
- N7. Browser tab body text clips at the side panel edge instead of reflowing (measured).
- N8. Shortcut dialog has no ✕, only an "Esc" text hint (measured).
- N9. Elicitation form: "Cancel / Decline / Submit" are near-synonyms at equal weight and "Submit" is generic; the Branch select lists its "Select" placeholder as a checkable option (measured).
- N10. Popovers from the agent selector and Add menu overlap the composer's top border by 4–6 px (measured).
- N11. Plan card shows three identical yellow "Medium" chips (measured).
- N12. `chat/plan.rs:62` `ICON_POP` uses ease-in-out for an entrance (code).
- N13. Raw `Color::BLACK.alpha` shadows instead of shadow tokens: `ui/src/overlay/mobile_sheet.rs:250`, `ui/src/base/switch.rs:97`, `app/src/rail_peek_view.rs:156`, `app/src/automation_canvas.rs:371` (code).
- N14. Icon button sizes drift across 20/24/28/32/36/40/44; rail rows are 30 px against 32 px tool buttons (`ui/src/shell/rail.rs:13`); `ui/src/composer/selector/setup.rs:273,318,331,382` use `.h(30.0)` (code).

## Refuted or narrowed hypotheses

| Sweep claim | Live result |
|---|---|
| Tab switching isn't animated | Refuted: default fade, see B3 |
| Tooltip delay is 80 ms | Refuted: first tooltip frame 400–580 ms after hover; exit ~100 ms. A keyboard-focused trigger still opens no tooltip (code comment `ui/src/overlay/floating.rs:7-8`, not tested) |
| Rail row actions are hover-only | Refuted: Tab focus reveals them with a ring |
| Icon buttons lack tooltips | Narrowed: rail, tab, tool strip and footer buttons have tooltips and names; composer icon-only `Button`s untested |
| Overlays have no enter/exit motion | Partly refuted: toasts fade and rise; palette, menus, dialogs and popovers appear instantly |
| User report: "no hover effect" | Narrowed: shell controls mostly have visible hover; the gaps are settings controls (S3), composer Add, close targets (B4) and faint washes (S14). The missing hand cursor (B1) is the universal part |

## Fix order (root causes first)

| Fix | Reach |
|---|---|
| `cx.press_cursor(Pointer)` and `cx.disabled_cursor(..)` in the root build | ~1000 clickables (B1) |
| Decide the app's entrance rule: `instant_entrances()` / `instant_changes()` on the root or the tab content, or `tx.instant()` in tab presses | tab switch (B3) and other default fades |
| One toaster layer, one offset, inset past tool strip and composer | B2 |
| `cx.focus_ring(..)` in the root build | ~70 focusables (S2) |
| Ghost icon `Button` for Dialog, Modal, Toast and Tab close | B4 |
| Press state in six base builders | S1 |
| `Spinner::build` reads reduced motion itself | ~40 spinners (S15) |

## Coverage gaps

- Phone layout, Rune desktop native, light theme: out of scope by decision.
- Not exercised live: pressed frames and Enter/Space on every settings control, MCP "Add server", tab and project drag, Modal close, the `matrix hold`/`matrix tools` expanded states, stacked toasts, composer context and usage readouts (no data in the seeded chat), S7 in the active-tab-under-`+` report (seen once, not reproduced).
- `Ctrl+K` didn't open the palette in one session; the rail Search button did. A harness cause wasn't ruled out.
- The 1016 `on_press` sites were swept by pattern, not read one by one; ~150 bare `row()`/`col()` presses with no hover are likely, mostly in settings and git panels. Re-sweep after B1 and S1.
- The seeded chat showed "Resume failed" after a reload in the shell pass; some overlays were triggered another way.

## Environment notes

- `clang` and `lld` were installed via apt to build the wasm bundle.
- `troupe-server` was built with `TERMUL_ALLOW_MISSING_CANVAS_BUNDLE=1` (no figcraft canvas), which doesn't affect these surfaces.
- Seed and serve script: `bun serve-world.ts <port> <root> <deviceId>` (session scratchpad, not committed).
