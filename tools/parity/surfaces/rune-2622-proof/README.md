# #2622 proof: a new Rune terminal takes the keyboard

`bun run parity:matrix --only terminal.session-interrupted,terminal.command-separators --client rune-web --against react`, with both surfaces typing right after New terminal (no click on the screen first).

- **Rune after:** `web-build.sh troupe-web` of this branch. **Rune before:** dev's `troupe-web` artifact from Rune run 48188273979 (8a2d1ef), before this fix.
- **React:** `bun run build:web` of this branch. **Server:** release `troupe-server`.

| File | What it shows |
| --- | --- |
| `before-no-click-rune.png` | Before: Rune after New terminal and typing `echo one` / `echo two`. The screen stays empty, the keys reached nothing, and the server log has no `command_editor_submit` from Rune. |
| `command-separators-no-click-pair.png` | After, React left and Rune right: both ran the two commands, with separators and status dots. |
| `session-interrupted-no-click-rune.png` | After: Rune ran `exit` and shows Session Interrupted. React web still shows no card after `exit` (#2621), so the surface reads `unverified`. |
| `matrix.md` | The two matrix rows. |
