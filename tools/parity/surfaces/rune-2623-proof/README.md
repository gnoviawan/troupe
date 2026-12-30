# PR #2623 proof: Rune UI polish, third batch (plus frames for #2545 and #2593)

All frames come from `bun run parity:matrix --client rune-web --against react`, run against one seeded `troupe-server-rune-web`: artifact 16219604320, which carries #2598's signed-device sign-in. Each image has three rows: React, then Rune before, then Rune after. Each is a 2x crop of the 1280x800 desktop frame.

## #2545 and #2593 (merged): fields centre their line

- **Rune after:** `dev` at the #2593 merge, 1590a17, built with `scripts/rune/web-bundle.sh`. It includes #2528, so the web client signs in again.
- **Rune before:** the same commit with #2545 and #2593 reverted.
- **React:** `bun run build:web` of 1590a17.

| File | What it shows |
| --- | --- |
| `1-create-branch-dialog.png` | Create branch. Before, the field's text sat at the top of its box (0 px above, 16 below). After, it sits in the middle, as in React. |
| `2-git-changes-filter.png` | The 28 px "Filter changes" field. Before, its text sat at the top; after, it is centred (`panel_field_h`, 6 px above and below). |
| `3-settings-shortcuts-filter.png` | The shortcuts filter (`SettingsFilter`). #2593 centred its text. This frame also showed the glyph still at the top and no focus edge after a click; #2623 fixes both (frame 5). |
| `matrix-2545-2593-before.md`, `matrix-2545-2593-after.md` | Matrix reports for git.changes, git.create-branch, git.stash-dialog, settings.app, settings.app-shortcuts, chat.transcript and rail.project-list. Every surface keeps its status. |

#2545's chevron change (glyphs turn, not layers) shows no difference at rest. Its proof is the tests in #2545: `needs_gpu()` reports `None` for an open turn and an open rail group, where it reported `TurnedLayer` before.

## #2623: palette band, settings filter, Git history filter

- **Rune before:** `dev` at 5948313.
- **Rune after:** this branch.
- `dev` at 5948313 doesn't compile (see #2616). Both builds have #2616's one-line fix applied locally; it is not part of this branch.
- **React:** `bun run build:web` of 1590a17.

| File | What it shows |
| --- | --- |
| `4-palette-band-focus.png` | The palette's search band with its field focused. React's bottom hairline is `focus-ring`. Before, Rune's was `border`; after, it is `focus-ring`. |
| `5-settings-filter-glyph-focus.png` | The shortcuts filter while typing. Before: the glyph sat at the top and the field had no edge. After: the glyph is centred and the 2 px focus edge shows, as in React. |
| `6-git-history-filter.png` | The 28 px history filter: its text moves 2 px up, to the middle. React's toolbar also has a branch select, a search glyph and the `/` hint, which Rune lacks (#2525). |
| `matrix-before.md`, `matrix-after.md` | Matrix reports for palette.open, settings.app-shortcuts and git.history. Every surface keeps its status (needs-review). |
