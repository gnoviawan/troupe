# Table download menu (#2565)

Measured with `bun run parity:matrix --only chat.table-download --client rune-web --against react`.
React is `dist-web` from this branch. Rune is `apps/rune/target/web-troupe` from this branch plus a
local, uncommitted copy of the platform fix in PR #2570 (`device_platform` sends `web` when the
wasm OS name is empty). That fix is not in this PR. Without it the host answers
`PAIRING_INVALID_DEVICE` and Rune never reaches the shell.

`download-menu-pair.png` is React on the left and Rune on the right. Both open CSV and Markdown.

Matrix row (`/tmp/troupe-parity/out-2565b/report.md`):

| Surface | Status | Checks | Perceptual |
| --- | --- | --- | --- |
| `chat.table-download` | needs-review | 12/12 ref, 12/12 rune | 20.3% / 2.90% |

`d-menu`: click Download table, present CSV and Markdown. Reference pass, candidate pass.

The pixel gap is the chat column (code chips, table width, mermaid block), not the menu.
The menu labels match.
