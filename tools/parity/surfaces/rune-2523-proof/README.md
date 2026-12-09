# #2523 proof: the Rune web client paints while sub-agents run

Lane: `bun tools/parity/lanes/subagents-repaint.ts --server-bin <troupe-server> --dist <dist-web>`,
with `TROUPE_RUNE_TROUPE_WEB` set to the `troupe-web` build. It sends `matrix subagent` and
takes a frame 5 s and 20 s after Send, on the CPU canvas (the headless default). At each frame,
the first row's title must be painted where the client places it (Rune's mirror box), so it
differs from the frame before Send there. The 20 s frame must also differ from the 5 s one.

The parity matrix (`run.ts`) has no surface for this. Its checks read Rune's accessibility
mirror, which stayed current through the freeze, so a matrix surface would not catch it. Only a
pixel check of the painted frame does.

The pair was built at `1bf45d8`, from before #2499. Builds made after #2499 can't sign in under
the parity harness yet (`PAIRING_INVALID_DEVICE`; the fix is a separate harness PR).

- `before-rune-5s.png` and `before-rune-20s.png`: the `troupe-web` CI artifact of run 47883081132
  (`1bf45d8`). Both frames are byte-identical (md5 `5ca27076…`) and show the launcher with the
  typed prompt. The lane fails with `the 5 s frame does not paint the running row`,
  `the 20 s frame does not paint the running row` and `the 20 s frame is the 5 s frame`.
- `after-pair-5s.png` and `after-pair-20s.png`: React on the left, Rune on the right. Rune is
  built at `1bf45d8` with this branch's `beam.rs`. Both clients show the running group and both
  rows, and their timers move on (4s, then 19s). The lane passes for both clients.
