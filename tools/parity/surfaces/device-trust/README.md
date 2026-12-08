# Device trust parity surface (d9 / #2381)

Defines the Rune ↔ React parity surfaces for device trust:

- `device-trust.paired-devices` — Settings → About → Paired devices (`Paired devices`, empty/loading/error/policy-off states, pending short-code approve/reject, approved revoke, `This device` badge).
- `device-trust.pairing-qr` — `pairing.create` QR panel (`Full control` / `View only` segmented access selector, `Expires in M:SS` countdown, auto-regenerate on expiry, `New code`, `Turned off by your administrator`, `SecureContextRequired` notice).
- `device-trust.revoke-confirm` — destructive `Revoke device?` / `Revoke this device?` confirmation dialog.
- `device-trust.pending-approval` — full-screen `Waiting for approval` gate with 6-digit approval code and `Cancel`.
- `device-trust.rejected` — full-screen `This device was not approved` gate with `Pair again`.

## Parity checklist & matrix alignment

- `settings.app-about` (where `Paired devices` mounts in both React and Rune) is already registered in `RUNE_SHELL_SURFACES` (`tools/parity/drivers/rune-apps.ts`).
- `DEVICE_TRUST_SURFACES` lives under `tools/parity/surfaces/device-trust/index.ts` and is validated by `tools/parity/__tests__/device-trust.test.ts` against `apps/rune/crates/model/src/device_trust.rs` without altering `tools/parity/surfaces/index.ts` before unit d8 (React) merges into `dev`.
- Once d8 merges into `dev`, run the live visual matrix for both default and administrator-off policies:

```sh
bun run parity:matrix --only settings.app-about --client rune-web --against react
TROUPE_REMOTE_POLICY=off bun run parity:matrix --only settings.app-about --client rune-web --against react
```
