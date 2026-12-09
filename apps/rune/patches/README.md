# Troupe's patches to Rune

Troupe builds Rune at one pinned rev (`apps/rune/rune.pin`). When Troupe needs
a change in Rune before upstream has it, the change lives here as a numbered
patch series on top of that rev.

| Patch | What it changes | Upstream issue |
|---|---|---|
| `0001-web-a11y-menu-tooltip-combobox-roles.patch` | The web mirror gives menus and tooltips their ARIA role and container, and mirrors a combobox trigger as `role="combobox"` with its name | Drafted, not filed |
| `0002-web-a11y-terminal-grid-rows.patch` | The web mirror reads a `grid` (a terminal screen) as one text line per non-blank row, as the native tree's text runs | Drafted below, not filed |
| `0003-text-input-centres-a-single-line.patch` | A single-line text field taller than its line centres the line, as a web `<input>` does, instead of drawing it at the top of its box | Drafted below, not filed |
| `0004-web-a11y-text-field-name.patch` | The web mirror keeps a text field's accessible name and its empty-field placeholder. A secret value stays out. `scripts/rune/web-bundle.sh` applies this patch on the pinned checkout before it compiles | Drafted below, not filed |

CI checks that the series applies. `scripts/rune/web-bundle.sh` applies `0004` on the
Cargo checkout of the pinned rev before it compiles the web bundle. The other patches
stay out of that build. A fork can carry the whole series through a `[patch]` of the
scratch clone.

## Rules

- One change per patch, made with `git format-patch` against the pinned rev
  and named `NNNN-short-name.patch` (`0001-...`, `0002-...`). The number sets
  the apply order.
- Upstream takes issues, not pull requests. File an issue on
  `anomalyco/rune` for every patch and put its URL in the patch's commit
  message, so the patch can be dropped when upstream fixes it.
- Bumping the pin means checking the series again: drop patches upstream
  absorbed, then rebase the rest.

## Check and build the series

```sh
node scripts/rune/apply-patches.mjs
```

The script fetches the pinned rev, applies the patches in order with
`git am`, and exits 1 at the first patch that does not apply. Pass
`--out DIR` to keep the result: a clone with the branch `troupe/<rev>`, ready
to push to a fork that `apps/rune/Cargo.toml` can point at. With no patches it
does nothing and passes.

## Upstream issue drafts

### 0002: the web mirror drops a terminal grid's text

At `9d4b463`, `runtime/web/a11y.rs` `web_a11y_items` has no case for an element with
`vis.grid`. A `grid` has no `TextSpec` of its own, so the mirror emits nothing for it: a
terminal's screen never reaches a screen reader or the browser's Find on the web, while the
native tree reads each row as a `TextRun` (`a11y/text.rs` `a11y_grid_rows`). Repro: a
`grid(20, 8.0, 19.0, rows)` with rows `"$ ls"` and `"hello  world"`; `web_a11y_items()` is
empty. Suggested fix, which Troupe carries as a patch: mirror each non-blank row the grid shows
as a `text` item at its row's rect in the row's font (`GridRow::reading` gives the text), with
the test `mirrors_a_terminal_grids_rows_as_lines_of_text`. Rune sources such as `a11y.rs` are
CRLF, so `scripts/rune/apply-patches.mjs` runs `git am --keep-cr` and this folder's
`.gitattributes` keeps patches byte for byte.

### 0003: a single-line text field draws its line at the top of its box

At `9d4b463`, a `text_input(...).single_line()` with a fixed height taller than its line draws
the line at the top of its content box. `Measurement::place` (`runtime/anchor.rs`) copies the
padding-plus-border insets from layout, and the caret (`selection/caret.rs`), selection, hit
testing and paint all place the line at `top + inset[1]`. A web `<input>` centres its line, so
every app has to pad each field by hand for each height it uses. Repro: a 200x32 single-line
field in a 12/16 style; when it is focused, `Runtime::elements()` gives its caret at the field's
top (0 pt above, 16 pt below). Suggested fix, which Troupe carries as a patch: in `place`, give a
single-line input's spare height (`h - inset[1] - inset[3] - style.line_px()`, when positive)
half to `inset[1]` and half to `inset[3]`. A field whose line fills its box and a multi-line
field (a textarea fills from the top) keep their insets. Tests:
`runtime/single_line_centre_tests.rs` (`a_tall_single_line_field_centres_its_line`,
`a_single_line_field_its_line_fills_is_unchanged`, `a_multi_line_field_keeps_its_line_at_the_top`).
At the pinned rev, `cargo test -p rune --lib runtime::` (skipping the GPU-backed render, pixel-snap
and paint-build tests, which crash without a GPU) passes 910 tests with the patch and 907 without
it, and no test fails in either run.

### 0004: the web mirror drops a text field

At `9d4b463`, `web_a11y_items` skips every node with `input` (`if n.input.is_some() || n.is_secure()`).
A field's label and its placeholder never reach the DOM. The native tree names the field from
`El::label` and sets the placeholder apart (`a11y_input`); a placeholder is not the name. React
paints the label as screen-reader text and the empty field's placeholder as its own string.
Suggested fix, which Troupe carries as a patch: mirror the field as a `textbox` with that name
(`aria-label`) and that hint (`aria-placeholder`, so the mirror does not paint a second hint),
and leave `value` empty when the field is secret. Tests: `a11y_field_tests.rs`. The patch applies
on the pinned rev by itself, and it still applies after `0001`–`0003`.
