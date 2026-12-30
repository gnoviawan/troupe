# Phone terminal actions sheet and drawer Editors section proof (#2521)

Measured on this branch with the phone profile (390x844, touch). Each PNG is a
pair: React on the left, Rune on the right.

| Surface | React checks | Rune checks | Max exact px | Max perceptual px | Matrix status |
| --- | --- | --- | ---: | ---: | --- |
| `phone.terminal-actions` | 11/11 | 11/11 | 188590 | 6193 | needs-review |
| `phone.drawer-editors` | 14/14 | 14/14 | 18034 | 6696 | needs-review |

`phone.terminal-actions` opens the header More sheet, then New terminal, then
the header's "Terminal actions" (`d-sheet`). `phone.drawer-editors` opens the
drawer on Editors ("No open editors", `b-editors`), then Browse files
(`c-files`), opens `notes.txt` and reopens the drawer (`d-open`): the drawer
preselects Editors and lists the file with its Close.

Reproduce with the React web build (`bun run build:web`), a `troupe-server` with
`rune-web` (the `troupe-server-rune-web` CI artifact) and this branch's
`troupe-web` bundle (the Rune workflow's `troupe-web` artifact):

```sh
TROUPE_RUNE_TROUPE_WEB=/path/to/troupe-web \
bun run parity:matrix --profile phone --only phone.terminal-actions,phone.drawer-editors \
  --client rune-web --against react --server-bin /path/to/troupe-server --out /tmp/p2521
```

Remaining visual differences, none from this PR's code. The large exact count
on `phone.terminal-actions` is the terminal's black canvas antialiasing; the
perceptual count is small.

- Sheet rows use the shared `ui::mobile::sheet_row` (16 px label, 8 px inset):
  React's sheet rows are `text-sm` (14 px) at 12 px. Every Rune phone sheet
  shares this.
- The drawer footer's primary pill (New chat, New terminal, Browse files) is
  drawn at 16 px in the `primary` fill: React's is 14 px in `default`. The pill
  predates this PR.
