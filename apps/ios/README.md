# Troupe for iPhone

The screens are Compose Multiplatform and live in `apps/android`; the module `:shared` there joins them
into the static framework `TroupeShared`. This folder holds what Xcode needs around it: the start of the
app in Swift, its icon and `Info.plist`, and the test that walks through it.

On a Mac with Xcode, JDK 17 and [XcodeGen](https://github.com/yonaskolb/XcodeGen):

```sh
cd apps/ios
xcodegen generate
open Troupe.xcodeproj
```

Xcode builds the framework itself, through Gradle. The project file and `Info.plist` are written from
`project.yml` and are not committed. The app icon is `ic_launcher_foreground.xml` of the Android app on its
background colour. Logos and fonts come straight from `:core:design`, so both apps carry the same files.

The app starts in `PhoneApp.kt` of `:shared`; `ApplePhoneServices` and `ApplePhone` beside it are what an
iPhone gives the shared app. Opened with the argument `-tour` it shows the parts of the design system instead.

`.github/workflows/ios-app.yml` builds the app for the simulator and, unsigned, for a phone, runs the walk
and uploads its film and pictures as `ios-evidence`.

`.github/workflows/ios-e2e.yml` runs the real app on a simulator against a real troupe-server on the same Mac,
with the projects, chats and fake agents of the Android suite (`apps/android/e2e/server-fixture.ts`):
`e2e/app.sh` measures a cold start and films `AppTests`, and uploads both as `ios-e2e-evidence`.
