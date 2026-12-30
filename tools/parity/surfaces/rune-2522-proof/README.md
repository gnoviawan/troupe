# Settings search and Keyboard shortcuts proof (PR #2522)

Measured on this branch. Both React and Rune pass every action and check in
`settings.app` (14/14) and `settings.app-shortcuts` (18/18). Each `*-pair.png` is
React on the left and Rune on the right.

| Surface | Step | What it shows |
| --- | --- | --- |
| settings.app | c-search | "scrollback" typed: `1 result`, the Scrollback result, the Clear search button |
| settings.app | d-search-open | The result opened Terminal, opened the closed Advanced card and marked the Scrollback row |
| settings.app | e-search-empty | `No settings match "scrollbackzzqx".` and Clear search |
| settings.app-shortcuts | d-filter-empty | `No shortcuts match "zzqx".` and Clear filter |
| settings.app-shortcuts | e-filter-cleared | Clear filter brings the shortcuts back |
| settings.app-shortcuts | f-conflict | F2 recorded on "Show or hide projects": the conflict notice with Use anyway |
| settings.app-shortcuts | g-use-anyway | Use anyway bound F2: `Default Ctrl+B` and the row's reset button |

| Surface | React checks | Rune checks | Max exact px | Max perceptual px | Matrix status |
| --- | --- | --- | --- | --- | --- |
| settings.app | 14/14 | 14/14 | 328279 | 33480 | needs-review |
| settings.app-shortcuts | 18/18 | 18/18 | 174503 | 27828 | needs-review |

Reproduce, with `troupe-server` from the newest `troupe-server-rune-web` artifact on `dev`
and the Rune bundle from `scripts/rune/web-bundle.sh <dir>` (or this PR's `troupe-web` artifact):

```sh
bun run build:web
TROUPE_RUNE_TROUPE_WEB=<web dir> bun run parity:matrix --only settings.app,settings.app-shortcuts \
  --client rune-web --against react --server-bin <troupe-server> --out /tmp/p --state /tmp/ps
bun run parity settings.app --out /tmp/p
bun run parity settings.app-shortcuts --out /tmp/p
```

Remaining differences:
- React scrolls a search jump's row to the top of the page (`block: 'start'`). Rune scrolls
  only as far as needed. In `d-search-open` the Terminal page fits, so Rune does not scroll.
- The text in Rune's filter and search fields sits a few pixels higher than React's, and the
  Rune web build draws its text with slightly different metrics. Both predate this PR.
- React keeps the recorder's focus ring after Use anyway (`g-use-anyway`). Rune's recorder
  has no focus ring once it stops recording.
