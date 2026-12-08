# Git history keys, detail actions and changes multi-select (#2520)

Measured on this branch: the `git-select` lane passes all seven steps in both the React and
the Rune web client against one seeded world, and both leave the repository in the same state
(README.md and notes.txt staged together). Each `pair-<step>.png` is React on the left and
Rune on the right.

| Step | What it checks | React | Rune |
| --- | --- | --- | --- |
| 1-changes | the Changes list shows README.md | pass | pass |
| 2-selected | click README.md, Shift-click notes.txt: the header reads `· 2 selected`, no second Diff tab | pass | pass |
| 3-staged-both | one row's Stage changes stages both selected files (`git diff --cached`) | pass | pass |
| 4-history | View all opens the History tab | pass | pass |
| 5-arrows | click the newest commit, ↓ ↓ ↑: `add utils` is selected (its full hash shows) | pass | pass |
| 6-parent | its parent hash link selects the initial commit | pass | pass |
| 7-copied | Copy hash toasts `Copied <short hash>` | pass | pass |

Parity matrix on the existing git surfaces (`--client rune-web --against react`):

| Surface | Status | Max exact px | Max perceptual px |
| --- | --- | ---: | ---: |
| git.changes | needs-review | 42709 | 15505 |
| git.history | needs-review | 88899 | 22284 |
| git.commit-diff | needs-review | 502234 | 22284 |

### Matrix steps added for these flows

`git.changes` gained `c-select` (click README.md, Ctrl/Cmd-click notes.txt, check `2 selected`) and
`git.history` gained `d-arrows` (press the newest row, ArrowDown, check `add utils`/`Parent`),
`e-parent` (press the Parent link, check `initial commit`/`3 files changed`) and `f-copy` (Copy hash,
check `Copied`). Every action and check passed in both clients (`ref[] cand[]`):

| Surface | Status | Max exact px | Max perceptual px |
| --- | --- | ---: | ---: |
| git.changes | needs-review | 509877 | 16133 |
| git.history | needs-review | 109152 | 23657 |

`matrix-git-changes-c-select.png`, `matrix-git-history-d-arrows.png`, `-e-parent.png` and
`-f-copy.png` are those steps, React left and Rune right. The large exact count on `git.changes`
is the diff view the first click opens (Rune's diff layout differs, as before this PR).

Rune build note: this run used the `troupe-web` artifact of `d1f69b6`. Rune builds after the
merge of `dev` (which brought #2499, Rune's own device-key sign-in) do not reach the launcher in
this harness ("the mirror never showed What should we do in alpha?"), with a troupe-server built
from the same tree. That is outside this PR; the steps above exercise no code changed since
`d1f69b6` except the detail-pane lookup, which the unit test covers.

`matrix-git-history-{react,rune}.png` is the History tab step: Copy hash, the Copy full hash
icon and the Parent link now match. The remaining differences predate this change: the
History toolbar's title and detail toggle, the date format in the detail pane, the
commit-file row's status letter and counts, and the diff view's layout.

Reproduce from the repository root, with Rune web from the PR's `troupe-web` CI artifact:

```sh
bun run build:web
TERMUL_ALLOW_MISSING_CANVAS_BUNDLE=1 cargo build --release \
  --manifest-path src-tauri/Cargo.toml --bin troupe-server --features standalone-server
TROUPE_RUNE_TROUPE_WEB=/path/to/troupe-web \
  bun tools/parity/lanes/git-select.ts --root /tmp/git-select \
  --server-bin src-tauri/target/release/troupe-server --dist dist-web
TROUPE_RUNE_TROUPE_WEB=/path/to/troupe-web \
  bun run parity:matrix --only git.history,git.commit-diff,git.changes \
  --client rune-web --against react --server-bin src-tauri/target/release/troupe-server
```
