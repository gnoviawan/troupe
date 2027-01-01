# Troupe for Android

Kotlin, Jetpack Compose, single activity. minSdk 26, JDK 17 toolchain.

## Modules

The module list in `settings.gradle.kts` is fixed. Add code inside an existing module.

| Module | Holds | Convention plugin |
| --- | --- | --- |
| `:app` | The Android shell: Application, `MainActivity`, notifications, push, what the phone does for the app | `troupe.android.application` |
| `:shared` | The app itself for both phones: navigation, screen models, the app graph; on the iPhone also its shell, as the framework that `apps/ios` links | `troupe.kmp.feature` |
| `:core:model` | Protocol types (Kotlin Multiplatform: JVM + iOS simulator, kotlinx.serialization) | `troupe.kmp.library` |
| `:core:net` | WebSocket and HTTP client, auth and E2EE (Kotlin Multiplatform: OkHttp and JCA on JVM, NSURLSession and CryptoKit on iOS) | `troupe.kmp.library` |
| `:core:terminal` | Terminal emulator (VT parser and cell buffer, checked against Rune's recorded xterm screens) and the `/terminal/ws` client with `TerminalSession` screen snapshots (Kotlin Multiplatform, no UI) | `troupe.kmp.library` |
| `:core:cards` | The engine for cards in replies: reads an OpenUI Lang program, works it out with the reader's state and says what to draw and what to ask of the app ([README](core/cards/README.md); Kotlin Multiplatform, no UI) | `troupe.kmp.library` |
| `:core:data` | Session manager, repositories, Room cache, secrets (Kotlin Multiplatform: Room on framework SQLite, Keystore and DataStore on Android; the SQLite of iOS, Keychain and DataStore on iOS) | `troupe.kmp.android.library` |
| `:core:design` | `TroupeTheme`, tokens, fonts, shared composables (Compose Multiplatform: Android and iOS) | `troupe.kmp.compose` + `troupe.kmp.screenshots` |
| `:feature:hosts` | Sign-in, host picker, pairing | `troupe.kmp.feature` |
| `:feature:projects` | Project switcher and chat list | `troupe.kmp.feature` |
| `:feature:chat` | Transcript and composer | `troupe.kmp.feature` |
| `:feature:settings` | Settings | `troupe.kmp.feature` |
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
