# Rune Crew live E2E

This directory holds the Crew live journey run by `.github/workflows/rune-crew-e2e.yml`.

The job is intentionally a live end-to-end test, not a set of mocked view-model states:

1. `server-fixture.ts` starts the real `troupe-server` binary with a throwaway state directory and registers `tests/e2e/fake-longrun-agent.ts` as the only installed agent.
2. `run-crew-e2e.sh` starts the real `troupe-rune` desktop binary under Xvfb, attached to that server over loopback, with a throwaway app data directory.
3. `drive-crew.mjs` drives the running window through Rune's automation socket (`RUNE_DRIVE_SOCK`), clicking keyed controls or the centre of the element carrying the visible label. It does not use hard-coded coordinates.

The journey covers the Crew zero state, hiring, the member rail, the member chat and a deterministic fake-agent reply, Simple/Detailed, pause/resume, let-go confirmation, the suggested-id retry after rehiring a let-go name, and the 390×844 phone-width member list and chat.

## Artifacts

The workflow always uploads `rune-crew-e2e-artifacts`:

- numbered PNG screenshots for every verified state;
- `summary.md` with the pass/fail status of each named step;
- `drive.log` with the driver commands and replies (large `tree` replies are omitted);
- `app-stdout.log` and `app-logs/` with the Rune process logs;
- `fixture.log` and `server/server.log` with the isolated server logs.

## Running it manually

CI is the supported gate. On a Linux checkout with the two binaries already built, the equivalent invocation is:

```bash
sudo apt-get install xvfb xdotool mesa-vulkan-drivers
icd=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -1)
VK_ICD_FILENAMES="$icd" RUNE_CPU_FIRST=off xvfb-run -a -s '-screen 0 1280x900x24' \
  apps/rune/e2e/run-crew-e2e.sh \
  src-tauri/target/debug/troupe-server \
  apps/rune/target/debug/troupe-rune \
  /tmp/rune-crew-e2e
```

`workflow_dispatch` runs the same workflow without opening a PR and accepts a `reason` input so the run records why it was started.
