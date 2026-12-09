# PR #2539 proof: terminal Session Interrupted overlay and command separators

The frames come from `bun run parity:matrix --only terminal.session-interrupted,terminal.command-separators --client rune-web --against react` and `bun run parity` (pairs at 0.5 scale). Both clients ran against one seeded `troupe-server`.

- **troupe-server:** release build of this branch (`cargo build --release --bin troupe-server --features standalone-server`, with `TERMUL_ALLOW_MISSING_CANVAS_BUNDLE=1`; these surfaces don't use the canvas).
- **React:** `bun run build:web` of this branch.
- **Rune:** the dev `troupe-web` artifact from Rune run 48188273979 (8a2d1ef), which has #2539 and #2528.

| File | What it shows |
| --- | --- |
| `command-separators-pair.png` | `echo one`, `echo two` in a new terminal. React (left) and Rune (right) both draw a 1px border-coloured line between the commands and a green status dot beside each. Perceptual difference 0.50% of the frame. On the dashboard step before the terminal opens, the two clients already differ by about the same amount. Rune also shows the command editor's caret at the bottom. |
| `session-interrupted-pair.png` | `exit` in a new terminal. Rune (right) shows the Session Interrupted card. React (left) does not, see below. |
| `session-interrupted-rune.png` | Rune's card at full size: "Critical error", "Terminal pane exception", "Session Interrupted", the explanation, Reconnect Session and `REF::`. |
| `matrix.md` | The two matrix rows and their per-step regions. |

## Remaining differences

- **React web shows no overlay after `exit`.** The server log shows the PTY exit (`EOF reached, reader thread exiting`, `Reader thread ended`) right after React's `command_editor_submit`. React's check for "Session Interrupted" still failed after 15 s on both reruns, so the surface reads `unverified`. React's code renders the card when the exit sets the terminal's health to `disconnected` (`ConnectedTerminal.tsx:1767-1771,1965-2005`), and Rune follows that code. Why the web client doesn't is not yet traced. It is a React-side gap, reported separately, not a Rune difference.
- **Focus after New terminal.** React's new terminal takes keys at once. In Rune, typing right after New terminal reached nothing until the terminal was clicked. Both surfaces now click the screen first, so each client gets the keys. The focus difference is reported separately.
