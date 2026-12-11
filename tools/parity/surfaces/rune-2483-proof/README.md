# Proof for #2483 items 5, 6, 7 and 14: the Rune automation editor

Desktop profile, 1280x800, one seeded `troupe-server` world (`tools/parity/world.ts`, `seedAutomation`).

- **Left (React, the spec):** reference frames from `bun run parity:matrix --only automations.editor,automations.add-node --client rune-web --against react`, plus a temporary `add-after` surface that clicks "Add a step after Fetch the feed".
- **Right (Rune, this branch):** `troupe-dev` (debug build) under Xvfb with lavapipe, through the `rune-desktop` driver, with steps keyed by Rune element keys.

The Rune automation surfaces are still pending in `tools/parity/drivers/rune-apps.ts` (unit R9), so the matrix does not score them yet. Two local, uncommitted changes were needed to capture the Rune frames: the surfaces were added to `RUNE_SHELL_SURFACES`, and `TROUPE_RUNE_DATA_DIR` was left unset. With a device store, the seeded server refuses the Rune client's signed challenge (`PAIRING_INVALID_DEVICE`); the `rune-web` driver hit the same refusal.

| File | What it shows |
| --- | --- |
| `1-canvas-tools-pair.png` | The editor's bottom-centre "Canvas tools": Add a step, Select (pressed), Pan, Fit to view, Zoom in, Zoom out, Undo, Redo, Delete selected. The "+" on Fetch the feed's open output. |
| `2-add-menu-pair.png` | The toolbar "+" menu above the toolbar: "Search steps", then the kinds by group. |
| `3-search-no-match-pair.png` | "zzz" typed straight after opening: "No step matches." |
| `4-add-after-pair.png` | "Add a step after Fetch the feed": the menu opens at the "+". |
| `5-rune-edge-insert.png` | Rune: a selected edge offers "Insert a step here" at its middle. React shows the same on hover or selection. |

Remaining differences, none from this change: Rune draws no minimap, dot grid or "React Flow" attribution, and Rune's first view sits about 20 px further right.
