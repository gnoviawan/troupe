# iOS spike (K0)

Answers one question: should an iOS app share the Android app's Kotlin core and draw SwiftUI over
it (variant A), or share the UI too through Compose Multiplatform (variant B)?

This directory never merges. Only the `:core:model` Kotlin Multiplatform conversion in
`apps/android` does.

| Path | What it is |
|---|---|
| `settings.gradle.kts` | A Gradle build that includes `apps/android/core/model` and reuses the Android build-logic and version catalog |
| `shared/` | `SpikeStore` and `FakeHost` (wire frames decoded by `:core:model`), plus the Android markdown parser compiled in place. Framework `TroupeCore`, bridged to Swift by SKIE |
| `compose/` | Variant B screens in Compose Multiplatform. Framework `TroupeCompose` |
| `iosApp/project.yml` | xcodegen spec for `SpikeA`, `SpikeB` and their UI-test targets |
| `scripts/` | Simulator boot, launch timing, evidence capture |

Everything builds and runs in `.github/workflows/ios-spike.yml` on `macos-15`. Download the
`ios-spike` artifact for the screenshots, videos, launch times and sizes. On a Mac:

```sh
cd apps/ios-spike
../android/gradlew :shared:linkReleaseFrameworkIosSimulatorArm64 :compose:linkReleaseFrameworkIosSimulatorArm64
cd iosApp && xcodegen generate && open TroupeSpike.xcodeproj
```
