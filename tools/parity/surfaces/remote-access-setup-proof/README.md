# Remote access slice B proof: setup in two steps, then allow on join

Each state of "Set up remote access" in both clients, and the parity matrix row for the surface the seeded world reaches.

| File | What it shows |
| --- | --- |
| `react-1-sign-in.png`, `rune-1-sign-in.png` | Step 1 of 2: "Open {name} from anywhere", the body, "This computer's name" with the name to edit, Sign in with GitHub, Not now, I run my own server. |
| `react-2-phone.png`, `rune-2-phone.png` | Step 2 of 2, Connect your phone: the QR for `app.usetroupe.dev/c/{hostId}`, the three numbered steps, "Waiting for your phone. This updates by itself.", Copy link, I'll do this later. |
| `react-3-asking.png`, `rune-3-asking.png` | A device asks to join: "Safari on iPhone wants to open {name}", the code 482 913 to check, Full control (picked, focused) and View only, Allow and Deny. |
| `react-4-done.png`, `rune-4-done.png` | After Allow with Full control: "Safari on iPhone is connected", the full-control body, Done (focused) and Connect another device. |
| `matrix-pair.png` | The matrix's last frame of `settings.remote-access-setup`: React (reference) left, Rune web (candidate) right, on one seeded `troupe-server`. |
| `matrix.md` | The surface's matrix rows. |

How they were made:

- **Rune:** `cargo test -p troupe-app --lib remote_access_setup_states_png -- --ignored` renders the dialog in each state from the same fixtures as the tests (`capture_subtree_pixels`) to `setup-*.png` in the temp folder.
- **React:** the real `SetupRemoteAccessDialog` with the app's CSS, served by `vite --config vite.config.web.ts` from a throwaway harness page that sets the Troupe Connect store (signed out, or signed in and linked with the relay up), answers `/health` with `remotePolicy: unrestricted`, and passes the dialog a fake device transport (none; one pending "Safari on iPhone" with live code 482913; the same device approved with full control). Chrome screenshots `[data-testid="remote-access-setup"]`. The fixture names differ (React `contabo`, Rune `HOME`). The harness is in the PR comment.
- **Matrix:** `bun run parity:matrix --only settings.remote-access-setup --client rune-web --against react`, Rune web from this branch's `troupe-web` artifact (Rune run 50204007036, head 2317205e5), React from `bun run build:web` of this branch.
