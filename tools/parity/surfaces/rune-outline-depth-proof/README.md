# Outline depth menu proof

Measured on this branch with `bun run parity:matrix --only editor.outline-depth --client rune-web --against react`
(debug `troupe-server`, release `troupe-web` wasm build). React and Rune both pass every action and
check (12/12). Each `*-pair.png` is React on the left and Rune on the right.

| Step | What it shows |
| --- | --- |
| d-wide | The outline panel with its `H1–H3` depth trigger and no extra close button, as React |
| e-menu | The open menu: "Show headings down to", the H1 to H6 track with H3 active, Collapse all and Hide outline |

| Surface | React checks | Rune checks | Max exact px | Max perceptual px | Matrix status |
| --- | --- | --- | --- | --- | --- |
| editor.outline-depth | 12/12 | 12/12 | 34877 | 13212 | needs-review |

`e-menu` differs by 13205 perceptual px, less than `d-wide` before the menu opens (13212): the remaining
difference is the Markdown preview's own typography (heading sizes, the word count in the breadcrumb),
not the menu.
