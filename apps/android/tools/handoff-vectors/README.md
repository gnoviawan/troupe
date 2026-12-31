# Handoff summary vectors

`gen.ts` runs the PWA's handoff builder (`src/renderer/components/chat/handoff-summary.ts`) over a fixed set of inputs and writes the inputs and outputs to `feature/chat/src/androidHostTest/resources/handoff/vectors.json`. `HandoffSummaryParityTest` checks the Kotlin port (`feature/chat/.../work/HandoffSummary.kt`) against every vector.

Run it from the repository root. It needs Bun and no installed packages.

```sh
bun apps/android/tools/handoff-vectors/gen.ts          # rewrite vectors.json
bun apps/android/tools/handoff-vectors/gen.ts --check  # exit 1 when vectors.json is stale
```

The `Android parity` workflow runs `--check`, so a change to the PWA builder or its token helpers fails until the vectors are regenerated and the Kotlin port matches them again.

Tool-call inputs stay within the kinds the Android `describeToolCall` port handles like the PWA (read, edit, delete, execute, search, fetch, switch_mode, think, plan writes), with ASCII whitespace at the edges of tool input strings.
