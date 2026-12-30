# PR #2659 proof: the composer effort picker opens as a flyout (#2658)

All frames come from `bun run parity:matrix --client rune-web --against react` on one seeded `troupe-server`: the `troupe-server-live` artifact of this PR's Rune run (48330763697). The matrix agent ran with `MATRIX_AGENT_OPTIONS=1` and, locally only, also offered a Thinking option (`effort`: Low, Medium, High) and a footer `Style` choice. Two throwaway surfaces drove the steps: `chat.effort-flyout` (desktop) and `phone.effort-sheet` (phone). Neither the agent change nor the surfaces are committed.

- **React:** `bun run build:web` of this branch (React is unchanged).
- **Rune before:** the `troupe-web` artifact of `dev` at 73c5077 (Rune run 48305299147). Nothing under the selector changed between this branch's base and 73c5077.
- **Rune after:** the `troupe-web` artifact of this branch at ac53361 (Rune run 48330763697).

Desktop images are 2x crops of the 1280x800 frame, stacked top to bottom: React, Rune before, Rune after. Phone images are 390x844 frames, left to right: React, Rune before, Rune after.

| File | What it shows |
| --- | --- |
| `1-desktop-panel.png` | The open panel. Edit on the active model shows the level and a right chevron (before: a down chevron on a filled box). The footer row reads `Style · Terse ›`. |
| `2-desktop-effort-flyout.png` | Edit pressed. React and Rune after: a flyout to the right of the row, 8 px away, its first choice level with the row, the picked choice filled. Rune before: the choices expanded inline under the row and pushed Matrix Fast and Style down, with a tick. |
| `3-desktop-effort-picked.png` | Low picked: Edit reads Low, and the flyout stays open (`EditableRow`). |
| `4-desktop-footer-flyout.png` | Escape, then the Style row: its choices open beside the row. Rune before had no flyout to open (the matrix's click found no `Style: Terse` row). |
| `5-phone-launcher-sheet.png` | The phone launcher's pill. React and Rune after: the model sheet (Provider, Effort, Mode, Style, models). Rune before: the desktop panel squeezed onto the phone. |
| `6-phone-effort-choices.png` | The Effort row pressed: Low, Medium and High, with the picked one filled and no tick. Rune before has no Effort row to press. |
| `matrix-desktop-after.md`, `matrix-phone-after.md` | Matrix reports for the after runs: every step passes in both clients (needs-review for pixel differences). |
