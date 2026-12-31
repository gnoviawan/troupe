# PWA and Android parity harness

This harness draws the same screens on the web client and the Android app from one fixture. It scores each Android capture against the screen's reference. The `Android parity` workflow (`.github/workflows/android-parity.yml`) runs it and uploads the `parity-report` artifact.

## References

Android follows the approved redesign mockup for every screen the mockup covers. The PWA stays the reference for any screen the mockup does not cover. Each entry in `SCREENS` names its reference in its `mockup` field: a mockup screen id, or `null` for the PWA.

| Reference | Scored against | Bounds check | Fails the job |
| --- | --- | --- | --- |
| Mockup (`mockup: '<id>'`) | `mockup/<id>.png`, or `mockup/<id>-light.png` in the light theme, at 412x915 | No | Never. A missing Android capture is a warning. |
| PWA (`mockup: null`) | The PWA capture | Tag bounds within 2 dp | When either capture is missing |

The current table:

| Parity screen | Mockup screen | Why |
| --- | --- | --- |
| `composer` | `c-new-chat` | The new chat screen replaces the launcher. |
| `picker` | `c-agent-picker` | One agent and model sheet replaces the provider picker. |
| `shell` | `home` | Home replaces the launcher and the drawer. |
| `chat` | `chat-working` | The redesigned chat screen. No mockup shows a finished chat with no work, so this is the nearest. |
| `work` | `d-long-turn` | A finished turn folds to its summary. The plan bar and rail move into the Work sheet. |
| `hosts` | `b-switch-computer` | The sheet behind the header lists the computers, above the projects. |
| `chat-light` | `chat-working` (light) | The light version of the chat screen. |

No screen uses the PWA reference today. The redesign covers all seven.

For a mockup screen, the Android capture (scale 3) is averaged down to 412x915 and given the same perceptual score as before. The report shows the PWA capture as the before picture, then the mockup, Android and the diff. Most pixels on both sides are background, so the score stays high even for unrelated screens. The old drawer capture scored 95.7% against `home`. Read the diff image, not the number.

### Mockup images

`mockup/` holds the mockup screens the table names, as RGB PNGs at 412x915. `render-mockups.ts` writes them from the built mockup page:

```sh
bun tools/parity-android/render-mockups.ts --page <mockup dir>/index.html
```

The mockup page draws each phone at 390x844 CSS px with a 40 px status bar, a gesture bar and rounded corners. The Android captures are 412x915 dp with no status bar, no gesture bar and square corners. Scaling the 390x844 picture would make every element 5.6% wider than its spec and 7.7% taller. Cropping alone would leave the sizes wrong. So the script lays each phone out again at 412x915 (1 CSS px = 1 dp), hides the status bar, the gesture bar and the corners, and draws it at scale 3. It then averages the picture down with the same `downscale` that `compare.ts` applies to the Android capture.

Rerun the script after the mockup changes or after a screen's `mockup` changes. It needs Chromium (Playwright) and ffmpeg.

## Parts

| File | Role |
| --- | --- |
| `fixture.json` | Holds the world both sides draw: hosts, projects, agents, chats and `/ws` transcript events. |
| `screens.ts` | Lists the screens. For each one it gives the theme, the reference (mockup id or PWA) and the tags to compare, plus how each tag maps to a PWA selector. It also holds the known nits. |
| `stub-host.ts` | Answers the web client's HTTP and `/ws` traffic from the fixture inside Playwright. |
| `capture-pwa.ts` | Writes `<screen>.png` and `<screen>.bounds.json` for the web client at 412x915, scale 3. |
| `compare.ts` | Pairs the captures by screen name and scores each Android capture against its reference. For a PWA screen it also checks bounds per tag (2 dp tolerance). Writes `index.html`, `results.json` and `summary.md`. |
| `render-mockups.ts` | Renders the mockup images in `mockup/` from the built mockup page. |
| `mockup/` | The mockup images the table names, 412x915. |
| `report.html.ts` | Renders the HTML report and the job summary. |

The Android side is `apps/android/shared/src/androidHostTest/kotlin/dev/usetroupe/android/parity/`. `ParityFixture` reads the same `fixture.json` into the app's fakes and folds the transcripts with `TranscriptFold`. `ParityScreensTest` writes `shared/build/outputs/parity/<screen>.png` and `<screen>.bounds.json` from each node's `testTag`.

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

1. Add an entry to `SCREENS` in `screens.ts`. Set `mockup` to the mockup screen that covers it, or `null`. For a mockup id, run `render-mockups.ts`. Add a way to reach it in `capture-pwa.ts`.
2. Add a test with the same name to `ParityScreensTest`.
3. For each new tag:
   - Put a `Modifier.testTag("<tag>")` on the Compose element.
   - Add a selector for the matching web element to `TAGS`.

Tags follow the element's role, not the platform. Use `composer-send` on both sides, for example.
