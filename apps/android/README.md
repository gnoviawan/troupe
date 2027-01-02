# Troupe for Android

Kotlin, Jetpack Compose, single activity. minSdk 26, JDK 17 toolchain.

## Modules

The module list in `settings.gradle.kts` is fixed. Add code inside an existing module.

| Module | Holds | Convention plugin |
| --- | --- | --- |
| `:app` | Application, `MainActivity`, navigation host | `troupe.android.application` |
| `:core:model` | Protocol types (Kotlin Multiplatform: JVM + iOS simulator, kotlinx.serialization) | `troupe.kmp.library` |
| `:core:net` | WebSocket and HTTP client, auth and E2EE (Kotlin Multiplatform: OkHttp and JCA on JVM, NSURLSession and CryptoKit on iOS) | `troupe.kmp.library` |
| `:core:terminal` | Terminal emulator (VT parser and cell buffer, checked against Rune's recorded xterm screens) and the `/terminal/ws` client with `TerminalSession` screen snapshots (Kotlin Multiplatform, no UI) | `troupe.kmp.library` |
| `:core:cards` | The engine for cards in replies: reads an OpenUI Lang program, works it out with the reader's state and says what to draw and what to ask of the app ([README](core/cards/README.md); Kotlin Multiplatform, no UI) | `troupe.kmp.library` |
| `:core:data` | Session manager, repositories, Room cache, secrets (Kotlin Multiplatform: Room on framework SQLite, Keystore and DataStore on Android; bundled SQLite, Keychain and DataStore on iOS) | `troupe.kmp.android.library` |
| `:core:design` | `TroupeTheme`, tokens, fonts, shared composables | `troupe.android.library` + `troupe.android.compose` |
| `:feature:hosts` | Sign-in, host picker, pairing | `troupe.android.feature` |
| `:feature:projects` | Project switcher and chat list | `troupe.android.feature` |
| `:feature:chat` | Transcript and composer | `troupe.android.feature` |
| `:feature:settings` | Settings | `troupe.android.feature` |
| `:baselineprofile` | Baseline profile generator (device only) | `troupe.android.benchmark` |
| `:macrobenchmark` | Startup and frame-time benchmarks (device only) | `troupe.android.benchmark` |

Convention plugins live in `build-logic/src/main/kotlin/TroupePlugins.kt`. Every dependency
coordinate lives in `gradle/libs.versions.toml`. `troupe.android.screenshots` adds Roborazzi
screenshot tests on Robolectric to a module.

## Build

```sh
./gradlew assembleDebug
./gradlew testDebugUnitTest -Proborazzi.test.record=true   # PNGs in */build/outputs/roborazzi
./gradlew lintDebug
```

CI (`.github/workflows/android.yml`) runs the same three steps and uploads `app-debug-apk`,
`screenshots` and `reports` artifacts on each run.

To check a few modules on a branch without a pull request, run only their tasks. It takes a few
minutes and uploads `quick-screenshots` and `quick-reports`:

```sh
gh workflow run android.yml --ref <branch> -f tasks=':feature:chat:testDebugUnitTest :app:testDebugUnitTest'
```

A push to `feat/android` publishes the staging APK as the `android-nightly` pre-release. When pushes
come faster than builds, the build that runs still publishes, and after it the newest push. The pushes
in between are part of that one and get no nightly of their own. A manual run on `feat/android`
without `tasks` publishes too.

## The nightly updates itself

Install one nightly by hand, open Settings > Updates and tap "Allow updates": Android then shows its own page,
where the person allows this app to install apps, once. From then on the next nightlies come by themselves.
To turn that off, switch "Update automatically" off on the same page; "Check now" still works. Taking the
permission away in Android's settings stops it too.

- **What it reads.** Beside the APK the nightly job publishes `troupe-staging.json`, last: version code, name, size
  and SHA-256 (`.github/scripts/android-nightly-json.sh`). The address and both file names are in the app; nothing
  in that file is used as one. It is https to GitHub only, also after a redirect.
- **When it looks.** As the app comes to the front, at most once an hour, and from a job every six hours. Both only on
  Wi-Fi (an unmetered network). Mobile data is used only after a tap, which shows the size first.
- **What it installs.** A file of the size and SHA-256 that were published, which is this app, newer, and signed with the
  same key. Android checks the key again. A file that does not match its description yet is tried again an hour
  later. A version that Android refused is offered by hand only.
- **When it installs.** Once the app has been out of sight for five minutes, with no message or new chat on its way.
  It waits up to a day while notifications of the app are up, because Android takes them away with an update. A
  draft stays. Android 11 and older ask about every update, so there it is one tap on Home or Settings.

Only the `staging` build type has the code and the permissions (`app/src/selfUpdate`); every other one compiles
`app/src/noUpdate`, and the Android workflow checks the merged manifests. A staging build without the staging key
could not become the nightly, so it has no Updates on Settings, unless `-Ptroupe.updateFeed=<url>` points it at a
feed of its own, as for `e2e/self-update.sh`.

## Staging and performance

`staging` is the build to try on a phone: R8-minified and resource-shrunk like a release, not
debuggable, signed with the debug key, application id `dev.usetroupe.android.staging` so it sits
beside the debug app. CI uploads it as `app-staging-apk`.

```sh
./gradlew :app:assembleStaging -Ptroupe.composeReports=true   # + Compose stability reports in */build/compose_compiler
```

The baseline profile plugin adds `benchmarkStaging` and `nonMinifiedStaging` build types. Those
two compile `app/src/fakeHost` instead of `app/src/liveHost`: an in-app host that serves a fixed
large transcript through the domain's `HostLink`, so the real repositories, fold, mapping and
Compose code run without a socket. The journeys both test modules drive are in
`benchmark-journeys/`.

```sh
./gradlew :baselineprofile:connectedNonMinifiedStagingAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.androidx.benchmark.enabledRules=BaselineProfile
./gradlew :macrobenchmark:connectedBenchmarkStagingAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.androidx.benchmark.enabledRules=Macrobenchmark
```

`.github/workflows/android-perf.yml` runs both on an API 34 emulator: it uploads the generated
profile (`baseline-profile`, committed by hand as
`app/src/main/generated/baselineProfiles/baseline-prof.txt`) and the benchmark JSON
(`perf-results`), and writes a None vs Partial table to the job summary. Emulator numbers are
relative baselines, not phone timings.
