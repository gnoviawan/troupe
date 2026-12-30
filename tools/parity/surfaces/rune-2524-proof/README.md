# Proof for #2524: the composer's raised card sits flush with its tray

Frames from the parity matrix (`shell.dashboard`, `chat.transcript`), desktop profile, 1280x800.
- **Before:** React built from `dev` (the card is inset `px-1.5 pt-1.5`, radius 14) next to Rune's `dev` web bundle.
- **After:** React built from this branch next to Rune's `troupe-web` bundle from this PR's Rune run (836fb461).

| File | What it shows |
| --- | --- |
| `launcher-composer-before-after.png` | The launcher composer, cropped. Rows: before, after. Columns: React, Rune. |
| `chat-composer-before-after.png` | The in-chat composer, cropped, laid out the same way. |
| `after-react-dashboard.png`, `after-rune-dashboard.png` | The full after frames. |

After the change, the inner card shares the tray's top and side edges and its 20px radius, and the foot row (working copy, Connectors) sits under it. Both clients show the same shape.
