# Android perf gate: base against head

`.github/workflows/android-perf.yml` gates `apps/android` on the four macrobenchmarks, comparing the
PR's **base** commit against its **head** commit in one job, on one emulator, with the legs
interleaved **ABAB**.

This exists because of what Q1 measured: the same code's cold start took 602 ms in one run and
925 ms in another, on different runners (`/root/mobile-research/reports/Q1-perf-harness.md`). A
single-side run cannot tell a regression from a different machine, so the workflow compares the two
sides inside one runner instead of comparing a number against a stored baseline.

## What a run does

1. Checks out the head and resolves the base. On a pull request the head is GitHub's test merge of
   the PR into its base and the base is that merge's first parent, so the two differ by exactly
   the PR even when the branch is behind. On a push the base is the previous tip; on a manual run
   it is the `base_sha` input, or the previous commit. The base is checked out beside the head.
   If the base has no benchmark harness (`app/src/fakeHost`, `macrobenchmark`,
   `benchmark-journeys`), for example a base from before PR #3109 or a branch without the app,
   the job says so in the summary and passes: there is no base side to measure.
2. Builds `:app:assembleBenchmarkStaging` from both trees, and the harness
   (`:macrobenchmark:assembleBenchmarkStaging`) from the head only. Both app APKs are R8-minified
   `benchmarkStaging` builds carrying the committed baseline profile; both are signed with the CI
   runner's debug keystore, so they install over each other.
3. Boots one API 34 emulator and runs four legs on it: `A1` (base), `B1` (head), `A2` (base), `B2`
   (head). The harness APK is installed first and its instrumentation resolved from the device.
   Each leg installs that side's app APK, runs `coldStart`, `openLongChat`, `scrollLongChat`
   and `loadOlderPages` under `CompilationMode.Partial(BaselineProfileMode.Require)` (five iterations
   each, 15 for `openLongChat`, ten cold starts), and pulls the `benchmarkData.json`. Before `A1` the device settles: it
   runs the pending background dexopt, then one full discarded leg on the base APK. Without that,
   the first leg's cold starts ran 30 to 60 percent slower than every later leg's. Each leg logs
   the emulator's load average.
4. Compares the legs with `compare.ts` and appends the table to the job summary. The job fails when a
   rule below fails.

Why `Partial(Require)` and not `None`: the shipped APK is compiled with the committed profile, so
this is the configuration a user runs. It is also the mode that notices a profile that no longer
matches the code — a stale profile loses most of its gain, and that is a real regression.

## The rules

| Journey | Metric | Limit |
| --- | --- | --- |
| `openLongChat` | `frameOverrunMs` P90 | head more than **15 %** worse than base |
| `coldStart` | `timeToInitialDisplayMs` median | head more than **15 %** worse than base |

Everything else in the table is informational. The plan's M3 section set 15 % and 10 %. Cold start
was raised to 15 % on the coordinator's decision (2026-12-20): on identical app code its ratio read
up to +7.1 % across five runs, which left a 10 % limit too close to the noise, and a third leg per
side would cost too much CI time.

## Reading the table

A leg's frame cell is the percentile over **every frame of every iteration** of that leg, the way
`androidx.benchmark` computes its own P90 and the way Q1 reported its baseline. Cold start is the
median of the leg's starts. `Base` and `Head` are the median across the legs of that side.

Why pooled and not a percentile per iteration: an open-chat iteration draws about seven frames,
one or two of them the 400 ms turn-completion frames, so a P90 inside one iteration jumps between
about 300 ms and about 450 ms depending on that count. A bootstrap over one A-against-A run's
iterations put the per-iteration estimator's ratio noise above the pooled one's at every iteration
count: a median deviation of 10.6 against 6.4 percent at five iterations, and a P95 of 19.0
against 8.7 percent at 15 (`/root/mobile-research/reports/M3.md`). `openLongChat` also runs 15
iterations rather than five: it is the cheapest journey, and the pooled P90 then rests on about 110
frames instead of 35.

`Head/Base` is the ratio. `A spread` and `B spread` are the movement between the two legs of one
side: that is the noise floor of the run. A gate whose noise floor is as wide as its limit flips on
unrelated changes.

GitHub's job summary drops inline colours, so a failing row is marked `🟥` in the Journey and Gate
columns and restated under **Verdict** rather than painted red.

`openLongChat` waits for the UI to go idle and then 1.5 s before its measured block ends. The
reply text shows before the turn's completion folds in, and that fold draws the open's heaviest
frames. Without the settle, whether those frames landed in the trace was a race, and each
iteration's P90 came out at either about 140 ms or about 340 ms.

## Running it

- **On `feat/android` and `dev`:** automatic for every push that touches `apps/android/**`,
  `tools/perf-android/**` or the workflow. Base is the push before it, so a red run names the merge
  that made the app slower.
- **On a PR:** automatic only when the PR changes the workflow or a perf harness. To measure another
  branch before it merges, dispatch the workflow on it:
  `gh workflow run android-perf.yml --ref <branch> -f base_sha=$(git merge-base origin/feat/android <branch>)`.
- **A-against-A (noise check):** dispatch the workflow on the head commit with `base_sha` set to
  that same commit, for example
  `gh workflow run android-perf.yml --ref <branch> -f base_sha=$(git rev-parse <branch>)`. The job
  then also requires every gated head-against-base ratio to stay within 7.5 % of 1, and fails if one
  does not. The movement between the two legs of one side is reported but not gated: ABAB cancels
  that drift.
- **Canary:** dispatch on a scratch commit that adds a 50 ms sleep to the transcript fold; the
  `openLongChat` row must fail.
- **The compare script on its own:**

  ```sh
  cd tools/perf-android && bun test          # 11 tests over two fixed result files
  bun compare.ts --base A1.json --base A2.json --head B1.json --head B2.json \
    --base-sha "$BASE_SHA" --head-sha "$HEAD_SHA" --json perf-gate.json
  ```

  Run it from this directory: the repository's `bunfig.toml` preloads a jsdom setup that needs the
  JS dependencies installed, which the Android perf job does not have.

## Files

| File | What it is |
| --- | --- |
| `compare.ts` | Reads the legs, builds the table, applies the rules, writes the JSON. |
| `compare.test.ts` | `bun test`: two fixed result files, the failing row, the A-against-A ratio and spread. |
| `__fixtures__/base.json` | A healthy pair of numbers. |
| `__fixtures__/head-open-regression.json` | The same run with every open-chat frame 19 % slower. |
| `run-legs.sh` | Installs each side's APK, runs the journeys, pulls the JSONs and the Perfetto traces of both slides (ABAB). |
| `gradle-with-retry.sh` | One Gradle command, retried once: a Maven 429 on a cold cache is a flake. |

## Limits

- **Emulator numbers are relative.** A software GPU on a shared runner says nothing about a phone.
  Read the ratio, not the milliseconds.
- **The gate costs about as long as the benchmarks it replaces** (two builds plus four legs on one
  emulator). It replaced the head-only benchmark job rather than adding to it.
- **Five iterations per journey is what the plan asks for.** The A-against-A spread is the number to
  watch: if a change to the journeys widens it, the limits need revisiting, not the change.
