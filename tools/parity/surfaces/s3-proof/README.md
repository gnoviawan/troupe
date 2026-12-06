# Stable tunnel address settings parity captures

Measured: `bun run parity:matrix --only settings.app-about --client rune-web --against react` passed all configured checks in both clients in each run. Pair frames generated with `bun run parity settings.app-about --out <output>`.

| Policy | React | Rune | Max exact pixels | Max perceptual pixels | Status |
| --- | --- | --- | --- | --- | --- |
| default | pass | pass | 393909 | 31563 | needs-review |
| off | pass | pass | 374466 | 31563 | needs-review |
| view-only | pass | pass | 367764 | 52210 | needs-review |

Build: source `/root/kache/env.sh`, set `CARGO_TARGET_DIR=/tmp/s3-target`, discover Rune checkout with cargo metadata as `.github/workflows/rune.yml` does, then run `bash <checkout>/scripts/web-build.sh troupe-web --out /tmp/s3-web --no-html` from apps/rune and copy crates/web/index.html. Release compilation succeeded. React: `bun run build:web` succeeded.

Default environment: `TROUPE_SERVER_BIN=/root/termul/src-tauri/target/release/troupe-server TROUPE_RUNE_TROUPE_WEB=/tmp/s3-web`. Policy runs additionally set `TROUPE_REMOTE_POLICY=off` or `view-only`, `TROUPE_POLICY_SERVER_BIN` to that server binary, and `TROUPE_SERVER_BIN` to tools/parity/surfaces/policy-server.ts. This existing fixture changes health policy while allowing harness seeding.

Limits: the available November 29 server predates tunnel routes. Rune explicitly renders its load error; React silently retains Quick default. Thus these captures prove rendered defaults and policy copy, not real host tunnel provisioning. Host request/reply behavior is covered in settings_tunnel_tests.rs. Rust tests were not run locally per standing orders; Native `source /root/kache/env.sh; CARGO_TARGET_DIR=/tmp/s3-target cargo check -p troupe-app --tests` passed, with cached confirmation output `Finished dev profile [unoptimized + debuginfo] target(s) in 5.97s`. The selected Quick text is visible in pixels but absent from Rune's accessibility mirror; the matrix asserts the title, warning and save copy instead.

Remaining visual differences: Rune's pre-existing experimental section shifts About content; card spacing, fonts, icons, form width and wrapping differ. Rune uses its existing settings select and full-width button layout. QR payloads depend on disposable origins and credentials. No human parity verdict is asserted.

The absolute paths above record the measured sandbox environment. For another checkout, use your optional cache environment file, any disposable CARGO_TARGET_DIR, and set TROUPE_SERVER_BIN to an existing seeder-compatible troupe-server binary; find the Rune checkout via cargo metadata as described. Generated report headers intentionally preserve the actual comparison build path as provenance, not as a required runnable path. “Zero difference on every step: 0 of 181” in generated reports is a count of surfaces with zero differences, not a claim that the captured surface matches.

Final review-fix wasm rebuild passed in 19m19s (29,694,625 bytes); all three matrix runs were refreshed from that bundle. The s3 result files omit temporary raw-frame/diff paths and link the committed pair frames instead; report headings use the logical dist-web build name.

Final native confirmation after all review fixes: `source /root/kache/env.sh; CARGO_TARGET_DIR=/tmp/s3-target cargo check --offline -p troupe-app --tests` passed with `Finished dev profile [unoptimized + debuginfo] target(s) in 1.00s` on the completed cache. Rust tests were compiled, not executed. The target directory was deleted after verification. During concurrent external disk growth, free space briefly fell below 6GB between checks; builds were stopped immediately, own target deleted, and the over-limit rebuildable compiler cache cleared to recover the reserve before resuming.
