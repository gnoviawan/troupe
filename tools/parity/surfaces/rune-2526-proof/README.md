# PR #2526 proof: Rune UI polish sweep, first fixes

The frames come from `bun run parity:matrix --client rune-web --against react` and `tools/parity/lanes/widths.ts`. Both run against one seeded `troupe-server`, the dev `troupe-server-rune-web` artifact 16089391474.

- **Before:** Rune is the dev `troupe-web` artifact 16090530036.
- **After:** Rune is built from this branch with the CI recipe (`web-build.sh troupe-web`), and React is `bun run build:web` of this branch.

| File | What it shows |
| --- | --- |
| `1-focus-edge-1px.png` | A focused text field in five dialogs: New project, New group, Report a bug, the theme search and Create branch. React is on the left, Rune on the right. Both draw one 1px `focus-ring` edge. A pixel probe at x 560 (New project) and x 640 (New group) finds one edge row, #767879, at the same y in both clients. Before this PR, Rune drew no edge after a click or a dialog's autofocus. |
| `2-launcher-320.png` | The phone launcher at 320 px, React and Rune, before and after. Before, Rune's question was one 301 px line from x 9. After, it wraps and is centred, like React. |
| `3-new-tab-menu.png` | New tab menu. React no longer breaks "New terminal" onto two lines. Rune still shows "New termi…": the `MenuItem` label sizing lives in `ui/src/overlay/menu.rs`, which #2465 is changing (see #2525, item 3). |
| `4-collapsed-rail.png` | Collapsed rail, React, Rune before and Rune after: the divider, the open project kept plain, and the footer order. |
| `5-chat-title-fade.png` | A long rail chat title fades out instead of ending in "…". |
| `6-widths-900-after.png` | The widths lane at 900 px after the fix (React left, Rune right). |
| `matrix-before.md`, `matrix-after.md` | The desktop matrix reports. |
| `perceptual-diff.md` | Perceptual differing pixels per surface, before and after. 29 surfaces moved closer to React. Every surface kept its status: 42 needs-review, 7 broken and 2 blocked in both runs. |
