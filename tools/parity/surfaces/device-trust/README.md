# Device trust parity surface (d9 / #2381)

Defines the Rune ↔ React parity surfaces for device trust:

- `device-trust.paired-devices` — Settings → Remote access → Devices (the `Devices` group: `Let my devices make changes`, `Add a device`, empty/loading/error/policy-off states, pending short-code approve/reject, approved revoke, `This device` badge), scrolled into view in `d-devices-visible`. It moved out of About with the Remote access page (#2840); the steps open `Remote access`, not `About`.
- `device-trust.device-approval` / `device-trust.device-approval-on` — Settings → Remote access → Devices with the `Require approval for new devices` row, the host setting set off or on through `troupe-server devices approval off|on` before each client starts.
- `device-trust.new-device-notice` and `device-trust.view-only-banner` — `blocked`: both need a device that signed in through a linked Troupe Connect issuer, which the seeded world does not have.
- `device-trust.pairing-qr` — `pairing.create` QR panel (`Full control` / `View only` segmented access selector, `Expires in M:SS` countdown, auto-regenerate on expiry, `New code`, `Turned off by your administrator`, `SecureContextRequired` notice).
- `device-trust.revoke-confirm` — destructive `Revoke device?` / `Revoke this device?` confirmation dialog.
- `device-trust.pending-approval` — full-screen `Waiting for approval` gate with 6-digit approval code and `Cancel`.
- `device-trust.rejected` — full-screen `This device was not approved` gate with `Pair again`.

## Parity checklist & matrix alignment

- `settings.app-about` and `device-trust.paired-devices` are registered in `SURFACES` (`tools/parity/surfaces/index.ts`) and `RUNE_SHELL_SURFACES` (`tools/parity/drivers/rune-apps.ts`); `device-trust.pairing-qr` is registered in `SURFACES` as `blocked` until the seeded parity world provides a LAN/tunnel route and server-aligned clock.
- `DEVICE_TRUST_SURFACES` lives under `tools/parity/surfaces/device-trust/index.ts` and is validated by `tools/parity/__tests__/device-trust.test.ts` (including literal copy parity against `apps/rune/crates/model/src/device_trust.rs`).
- Run the live visual matrix (writing `pair.png` frames next to each step):

```sh
bun run parity:matrix --only device-trust.paired-devices,settings.app-about --client rune-web --against react
TROUPE_REMOTE_POLICY=off bun run parity:matrix --only device-trust.paired-devices --client rune-web --against react
```

## Recorded Rune vs React proof (`--client rune-web --against react`)

The table and differences below were measured when the list sat under Settings → About, before it moved to Remote access; rerun the matrix before relying on them.

Measured after merging React device-trust PR `#2527` (`dfe090bff`) from `origin/dev`, with freshly built React `dist-web` (`bun run build:web`) and Rune wasm (`scripts/rune/web-bundle.sh`):

| Surface | Status | Reference (React) | Candidate (Rune) | Last step (exact / perceptual) | Text / Icons / Boxes | Proof frame |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| `device-trust.paired-devices` | `needs-review` | 13/13 | 13/13 | 17.7% / 3.10% | 12.93% / 9.40% / 1.41% | `proof/device-trust.paired-devices.pair.png` |
| `settings.app-about` | `needs-review` | 7/7 | 7/7 | 38.4% / 3.39% | 11.15% / 7.24% / 2.16% | `proof/settings.app-about.pair.png` |

Remaining visual differences in `pair.png`:

1. **`Experimental` banner card (Rune-only)** at the top of Settings → About (`Experimental: the Rune client on Troupe ...` + `Switch back to the classic client`) offsets the upper `settings.app-about` fold vertically vs React.
2. **Server version string**: React renders `termul-server v0.7.0` vs Rune's `termul-server 0.8.198`.
3. **Standalone `Connect another device` card**: On the loopback-only parity server, React mounts `ServerQrPanel` directly (showing `Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead.`), whereas Rune's `settings_server::qr_panel` shows its localhost notice while `Paired devices` provides the `Pair a device` toggle (`device_trust_view::pairing_panel`) alongside `Refresh`.
4. **Error-card action button placement in `Paired devices`**: React places `Try again` inline on the right of the destructive alert banner; Rune stacks `Try again` beneath the alert banner inside the card.

## Device approval proof (#2869 Rune, #2870 React)

```sh
TROUPE_SERVER_BIN=<server with #2868> TROUPE_RUNE_TROUPE_WEB=<troupe-web build> \
  bun run parity:matrix --only device-trust.device-approval,device-trust.device-approval-on --client rune-web --against react
```

Both clients pass every action and check (11/11). The switch reads the host value in both states and stays disabled with the same host-only reason, because the matrix browsers hold no host-local proof. The remaining pixel difference is the page around the row: Rune's two-column section layout, the inline-code chip, and the device rows each run adds to the shared server.
