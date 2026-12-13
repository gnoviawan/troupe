# Troupe's patches to Rune

Troupe builds Rune at one pinned rev (`apps/rune/rune.pin`). When Troupe needs
a change in Rune before upstream has it, the change lives here as a numbered
patch series on top of that rev.

| Patch | What it changes | Upstream issue |
|---|---|---|
| `0001-web-a11y-tooltip-role.patch` | The web mirror gives tooltips their ARIA role and container. Upstream has since absorbed the rest of the original patch (menu containers and the combobox role and name) | Drafted, not filed |
| `0002-web-a11y-terminal-grid-rows.patch` | The web mirror reads a `grid` (a terminal screen) as one text line per non-blank row, as the native tree's text runs | Drafted below, not filed |
| `0003-text-input-centres-a-single-line.patch` | A single-line text field taller than its line centres the line, as a web `<input>` does, instead of drawing it at the top of its box | Drafted below, not filed |

The former `0004-web-a11y-text-field-name.patch` was dropped at `067b993`: upstream now mirrors
text fields itself (`runtime/web/a11y/tree.rs`), with the field's label as its name, its hint as
`aria-placeholder`, and no value for a secret field. One difference remains: with no label,
upstream names a field from its placeholder.

CI checks that the series applies. The web bundle (`scripts/rune/web-bundle.sh`) compiles
the pinned rev without the series. A fork can carry the whole series through a `[patch]` of the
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

At `413bddc`, `runtime/web/a11y/tree.rs` `web_a11y_items` has no case for an element with
`vis.grid`. A `grid` has no `TextSpec` of its own, so the mirror emits nothing for it: a
terminal's screen never reaches a screen reader or the browser's Find on the web, while the
native tree reads each row as a `TextRun` (`a11y/text.rs` `a11y_grid_rows`). Repro: a
`grid(20, 8.0, 19.0, rows)` with rows `"$ ls"` and `"hello  world"`; `web_a11y_items()` is
empty. Suggested fix, which Troupe carries as a patch: mirror each non-blank row the grid shows
as a `text` item at its row's rect in the row's font (`GridRow::reading` gives the text), with
the test `mirrors_a_terminal_grids_rows_as_lines_of_text`.

### 0003: a single-line text field draws its line at the top of its box

At `413bddc`, a `text_input(...).single_line()` with a fixed height taller than its line draws
the line at the top of its content box. `Measurement::place` (`runtime/anchor/layout.rs`) copies the
padding-plus-border insets from layout, and the caret (`selection/caret.rs`), selection, hit
testing and paint all place the line at `top + inset[1]`. A web `<input>` centres its line, so
every app has to pad each field by hand for each height it uses. Repro: a 200x32 single-line
field in a 12/16 style; when it is focused, `Runtime::elements()` gives its caret at the field's
top (0 pt above, 16 pt below). Suggested fix, which Troupe carries as a patch: in `place`, give a
single-line input's spare height (`h - inset[1] - inset[3] - style.line_px()`, when positive)
half to `inset[1]` and half to `inset[3]`. The incremental placement paths that also copy insets
(`commit/inline.rs`, `commit/retained/solve.rs`, `commit/remount/boundary/solve.rs`,
`commit/live_size/reflow.rs`) need the same step in an upstream fix; the patch covers the full
`place` only. A field whose line fills its box and a multi-line
field (a textarea fills from the top) keep their insets. Tests:
`runtime/single_line_centre_tests.rs` (`a_tall_single_line_field_centres_its_line`,
`a_single_line_field_its_line_fills_is_unchanged`, `a_multi_line_field_keeps_its_line_at_the_top`).
