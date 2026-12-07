# Modal fan-out for Rune UI parity audits

Fans `tools/bombadil/run.ts` exploration cells out across Modal Functions so a
full multi-profile React vs Rune audit finishes in minutes instead of running
serially on a local host.

## Prerequisites

- GitHub CLI (`gh`) authenticated with access to `gnoviawan/troupe` Actions artifacts.
- Modal CLI (`modal`) installed, with `MODAL_TOKEN_ID` and `MODAL_TOKEN_SECRET`
  exported in your shell environment (and a monthly spending limit configured in
  the Modal workspace dashboard). `audit.ts` reads `MODAL_TOKEN_ID` and
  `MODAL_TOKEN_SECRET` from the environment only; never write them into
  `~/.modal.toml`, the repo, or a Modal secret.
- The target commit SHA must include `tools/bombadil/run.ts` (landed by Q2).

```sh
export MODAL_TOKEN_ID=...
export MODAL_TOKEN_SECRET=...
```

To verify Chromium, Bombadil 0.8.0, and credential isolation inside the Modal
image without waiting for Q2:

```sh
TROUPE_AUDIT_SHA=<sha> modal run tools/bombadil/modal/app.py::smoke_check
```

## 1. Build matched audit inputs in CI

Dispatch `.github/workflows/ui-audit-inputs.yml` for the exact commit SHA you
want to audit:

```sh
gh workflow run ui-audit-inputs.yml -R gnoviawan/troupe --ref dev -f sha=<sha>
```

The workflow builds a release Linux x64 `troupe-server` with
`--features standalone-server` (embedding that SHA's React `dist-web/` and
figcraft canvas bundle, and stamping the SHA prefix into `troupe-server --version`),
reuses `troupe-web` from a successful `rune.yml` run at the same SHA (building
it only when none exists), and uploads both as `ui-audit-inputs-<sha>`.

## 2. Fan out exploration cells on Modal

Smoke run (12 cells: 2 clients × 3 profiles × 2 runs, 3 minutes each):

```sh
bun tools/bombadil/modal/audit.ts --sha <sha> --runs 2 --minutes 3 --budget-usd 2
```

Full audit (96 cells: 2 clients × 3 profiles × 16 runs, 10 minutes each):

```sh
bun tools/bombadil/modal/audit.ts --sha <sha> --runs 16 --minutes 10 --budget-usd 15
```

Filter to specific clients or profiles when debugging:

```sh
bun tools/bombadil/modal/audit.ts --sha <sha> --runs 1 --minutes 5 --client rune --profile desktop-zoom,phone --budget-usd 2
```

`audit.ts`:
1. Computes the cell matrix and estimated Modal cost, and exits non-zero before
   touching GitHub or Modal if the estimate exceeds `--budget-usd`.
2. Checks whether `troupe-audit-inputs/<sha>` already holds `troupe-server` and
   `troupe-web/app_bg.wasm`. If not, downloads `ui-audit-inputs-<sha>` via
   `gh run download` and uploads it into the `troupe-audit-inputs` Volume v2.
3. Invokes `modal run tools/bombadil/modal/app.py::audit`, which maps
   `explore_cell` across the matrix.
4. Pulls `<run-id>` from the `troupe-audit-runs` Volume v2 into
   `/tmp/troupe-ui-audit/<run-id>/`.

## Cell matrix and cost estimate

Each run fans over:
- Clients: `react`, `rune`
- Profiles:
  - `desktop`: `1280x800`, zoom `1.0`
  - `desktop-zoom`: `1024x768`, zoom `1.1`
  - `phone`: `390x844`, zoom `1.0`

Each cell runs as a Modal Function (not a Sandbox, which bills at a higher
rate) with 8 CPUs, 8 GiB RAM, and a 30-minute timeout, calling
`tools/bombadil/run.ts` unchanged:

```sh
bun tools/bombadil/run.ts --client <react|rune> --minutes <n> --port <819x> --zoom <z> --width <w> --height <h> --out <dir>
```

Cost estimate (published Modal rates as of 2026-12-01, with 2 minutes of boot
overhead per cell):

```text
cells * (minutes + 2) * 60 * (8 * $0.0000131 + 8 * $0.00000222)
```

- 12 cells × 3 minutes: `$0.44`
- 96 cells × 10 minutes: `$8.47`

## Security and isolation

- The Modal container image clones the public `gnoviawan/troupe` repo at the
  audit SHA and runs `bun install --frozen-lockfile`.
- The image installs no `gh` CLI and mounts no tokens or Modal secrets.
- Each cell writes only to its own `<run-id>/<cell-id>/` directory on
  `troupe-audit-runs` (one writer per cell directory) and commits on completion.
