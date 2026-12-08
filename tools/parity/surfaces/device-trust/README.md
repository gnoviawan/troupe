# Device trust parity surface (d9 / #2381)

Defines the Rune ↔ React parity surfaces for device trust:

- `device-trust.paired-devices` — Settings → About → Paired devices (`Paired devices`, empty/loading/error/policy-off states, pending short-code approve/reject, approved revoke, `This device` badge).
- `device-trust.pairing-qr` — `pairing.create` QR panel (`Full control` / `View only` segmented access selector, `Expires in M:SS` countdown, auto-regenerate on expiry, `New code`, `Turned off by your administrator`, `SecureContextRequired` notice).
- `device-trust.revoke-confirm` — destructive `Revoke device?` / `Revoke this device?` confirmation dialog.
- `device-trust.pending-approval` — full-screen `Waiting for approval` gate with 6-digit approval code and `Cancel`.
- `device-trust.rejected` — full-screen `This device was not approved` gate with `Pair again`.

## Parity checklist & matrix alignment

- `settings.app-about` and `device-trust.paired-devices` are registered in `SURFACES` (`tools/parity/surfaces/index.ts`) and `RUNE_SHELL_SURFACES` (`tools/parity/drivers/rune-apps.ts`); `device-trust.pairing-qr` is registered in `SURFACES` as `blocked` until the seeded parity world provides a LAN/tunnel route and server-aligned clock.
- `DEVICE_TRUST_SURFACES` lives under `tools/parity/surfaces/device-trust/index.ts` and is validated by `tools/parity/__tests__/device-trust.test.ts` (including literal copy parity against `apps/rune/crates/model/src/device_trust.rs`) and `tools/parity/__tests__/surfaces.test.ts`.
- Run the live visual matrix (writing `pair.png` frames next to each step):

```sh
bun run parity:matrix --only settings.app-about --client rune-web --against react
bun run parity:matrix --only device-trust.paired-devices --client rune-web --against react
TROUPE_REMOTE_POLICY=off bun run parity:matrix --only device-trust.paired-devices --client rune-web --against react
```
