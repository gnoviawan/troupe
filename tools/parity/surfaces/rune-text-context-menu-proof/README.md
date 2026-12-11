# Text field menu proof

Measured on this branch with `bun run parity:matrix --only dialogs.text-context-menu --client rune-web --against react`
(debug `troupe-server`, release `troupe-web` wasm build). React and Rune both pass every action and check
(7/7): a right-click on the Changes panel's commit summary opens Copy, Cut, Paste and Select All. Each
`*-pair.png` is React on the left and Rune on the right.

| Step | What it shows |
| --- | --- |
| c-menu | The menu at the press: Copy and Cut off with no selection, a separator, Paste and Select All, with Ctrl shortcuts |

| Surface | React checks | Rune checks | Max exact px | Max perceptual px | Matrix status |
| --- | --- | --- | --- | --- | --- |
| dialogs.text-context-menu | 7/7 | 7/7 | 43748 | 14045 | needs-review |

## Remaining differences

The menu matches React in the pair: its rows, separator, disabled Copy and Cut, shortcut labels, width
and place at the press. The perceptual pixels come from the rest of the shell, not from this surface:

- The rail's labels (New chat, Search, project names) draw brighter and heavier in Rune.
- The History rows' branch badges carry a tint in Rune (`feature/login` green, `main` blue).
- The Amend last commit checkbox draws with a brighter border in Rune.
- Text antialiasing differs between the browser's and Rune's text renderers throughout.

Each of these shows in every rune-web shell frame, so they belong to those surfaces' own parity work.
