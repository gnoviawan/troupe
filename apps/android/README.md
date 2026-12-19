# Troupe for Android

Kotlin, Jetpack Compose, single activity. minSdk 26, JDK 17 toolchain.

## Modules

The module list in `settings.gradle.kts` is fixed. Add code inside an existing module.

| Module | Holds | Convention plugin |
| --- | --- | --- |
| `:app` | Application, `MainActivity`, navigation host | `troupe.android.application` |
| `:core:model` | Protocol types (pure Kotlin/JVM, kotlinx.serialization) | `troupe.jvm.library` |
| `:core:net` | WebSocket and HTTP client, auth (OkHttp) | `troupe.android.library` |
| `:core:data` | Repositories, local cache, Keystore-backed secrets | `troupe.android.library` |
| `:core:design` | `TroupeTheme`, tokens, fonts, shared composables | `troupe.android.library` + `troupe.android.compose` |
| `:feature:hosts` | Sign-in, host picker, pairing | `troupe.android.feature` |
| `:feature:projects` | Project switcher and chat list | `troupe.android.feature` |
| `:feature:chat` | Transcript and composer | `troupe.android.feature` |
| `:feature:settings` | Settings | `troupe.android.feature` |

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
