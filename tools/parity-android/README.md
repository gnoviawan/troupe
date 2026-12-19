# PWA and Android parity harness

This harness draws the same screens on the web client and the Android app from one fixture. It compares where each tagged element lands and scores a pixel diff for each screen. The `Android parity` workflow (`.github/workflows/android-parity.yml`) runs it and uploads the `parity-report` artifact.

## Parts

| File | Role |
| --- | --- |
| `fixture.json` | Holds the world both sides draw: hosts, projects, agents, chats and `/ws` transcript events. |
| `screens.ts` | Lists the screens. For each one it gives the theme and the tags to compare, plus how each tag maps to a PWA selector. It also holds the known nits. |
| `stub-host.ts` | Answers the web client's HTTP and `/ws` traffic from the fixture inside Playwright. |
| `capture-pwa.ts` | Writes `<screen>.png` and `<screen>.bounds.json` for the web client at 412x915, scale 3. |
| `compare.ts` | Pairs the two sides by screen name, checks bounds per tag (2 dp tolerance), scores pixels and writes `index.html`, `results.json` and `summary.md`. |
| `report.html.ts` | Renders the HTML report and the job summary. |

The Android side is `apps/android/app/src/test/kotlin/dev/usetroupe/android/parity/`. `ParityFixture` reads the same `fixture.json` into the app's fakes and folds the transcripts with `TranscriptFold`. `ParityScreensTest` writes `app/build/outputs/parity/<screen>.png` and `<screen>.bounds.json` from each node's `testTag`.

## Run it

1. Build a web bundle that is not hosted (leave `VITE_TROUPE_HOSTED_WEB` unset): `bun run build:web`.
2. Capture the web side:
   ```sh
   bun tools/parity-android/capture-pwa.ts --dist dist-web --out parity/pwa
   ```
3. Capture the Android side in CI. The `android` job of the workflow does this.
4. Compare the two captures:
   ```sh
   bun tools/parity-android/compare.ts --pwa parity/pwa --android parity/android --out parity/report
   ```

Add `--only <screen>` to capture a single screen. Set `PARITY_DEBUG=1` to log `/ws` frames and write a DOM dump for each screen.

## Add a screen

1. Add an entry to `SCREENS` in `screens.ts`. Add a way to reach it in `capture-pwa.ts`.
2. Add a test with the same name to `ParityScreensTest`.
3. For each new tag:
   - Put a `Modifier.testTag("<tag>")` on the Compose element.
   - Add a selector for the matching web element to `TAGS`.

Tags follow the element's role, not the platform. Use `composer-send` on both sides, for example.
