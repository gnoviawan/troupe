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
