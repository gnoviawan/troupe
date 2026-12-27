# Vast.ai fan-out for Rune UI parity audits

Fans `tools/bombadil/run.ts` exploration cells out over containers on a machine
rented at Vast.ai, so a full multi-profile React vs Rune audit does not keep a
local host busy. `onvast.py` rents the machine, builds the image, runs the
containers and gives the machine back after ten minutes without work.

## Prerequisites

- GitHub CLI (`gh`) authenticated with access to `gnoviawan/troupe` Actions artifacts.
- `python3` and `ssh`. Nothing else is installed.
- The key of a Vast.ai account with credit: `vastai set api-key <key>`, or
  `VAST_API_KEY` in the environment. Never write it into the repo.
- The target commit SHA must include `tools/bombadil/run.ts` (landed by Q2).

To verify Chromium, Bombadil 0.8.0, and credential isolation inside the image
without waiting for Q2:

```sh
TROUPE_AUDIT_SHA=<sha> python3 tools/bombadil/vast/onvast.py run tools/bombadil/vast/app.py::smoke_check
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

## 2. Fan out exploration cells

Smoke run (12 cells: 2 clients × 3 profiles × 2 runs, 3 minutes each):

```sh
bun tools/bombadil/vast/audit.ts --sha <sha> --runs 2 --minutes 3 --budget-usd 2
```

Full audit (96 cells: 2 clients × 3 profiles × 16 runs, 10 minutes each):

```sh
bun tools/bombadil/vast/audit.ts --sha <sha> --runs 16 --minutes 10 --budget-usd 15
```

Filter to specific clients or profiles when debugging:

```sh
bun tools/bombadil/vast/audit.ts --sha <sha> --runs 1 --minutes 5 --client rune --profile desktop-zoom,phone --budget-usd 2
```

`audit.ts`:
1. Computes the cell matrix and estimated cost, and exits non-zero before
   touching GitHub or Vast.ai if the estimate exceeds `--budget-usd`.
2. Checks whether `troupe-audit-inputs/<sha>` already holds `troupe-server` and
   `troupe-web/app_bg.wasm`. If not, downloads `ui-audit-inputs-<sha>` via
   `gh run download` and stores it in the volume `troupe-audit-inputs`, which
   lies in `~/.local/share/onvast` and goes to the machine when a cell needs it.
3. Runs `app.py::audit` through `onvast.py`, which maps
   `explore_cell` across the matrix.
4. Pulls `<run-id>` from the volume `troupe-audit-runs` into
   `/tmp/troupe-ui-audit/<run-id>/`.

## Cell matrix and cost estimate

Each run fans over:
- Clients: `react`, `rune`
- Profiles:
  - `desktop`: `1280x800`, zoom `1.0`
  - `desktop-zoom`: `1024x768`, zoom `1.1`
  - `phone`: `390x844`, zoom `1.0`

Each cell runs in a container of its own with 8 CPUs, 8 GiB RAM, and a
30-minute timeout, calling
`tools/bombadil/run.ts` unchanged:

```sh
bun tools/bombadil/run.ts --client <react|rune> --minutes <n> --port <819x> --zoom <z> --width <w> --height <h> --out <dir>
```

Cost estimate, an upper bound: the smallest machine that `onvast.py` rents holds
4 cells at once, for at most $1.60 an hour, with 1 minute per cell to boot and 20
minutes for the start, the image and the idle time at the end:

```text
(ceil(cells / 4) * (minutes + 1) + 20) / 60 * $1.60
```

- 12 cells × 3 minutes: `$0.85`, about half an hour
- 96 cells × 10 minutes: `$7.57`, close to five hours. A machine with 64 cores
  (`ONVAST_CORES=64`) takes half as long.

## Security and isolation

- The image clones the public `gnoviawan/troupe` repo at the
  audit SHA and runs `bun install --frozen-lockfile`.
- The image installs no `gh` CLI and mounts no tokens or secrets. The key of the
  Vast.ai account never goes to the machine. Its owner can read what is on it.
- Each cell writes only to its own `<run-id>/<cell-id>/` directory on
  `troupe-audit-runs` (one writer per cell directory) and commits on completion.
