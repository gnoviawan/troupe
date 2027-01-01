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

`.github/workflows/ios-app.yml` builds the app for the simulator and films two walks (`ios-evidence`):

- `e2e/app.sh`, the real app against a real troupe-server on the same Mac, with the projects, chats and fake
  agents of the Android suite (`apps/android/e2e/server-fixture.ts`). It also measures a cold start.
  A red walk says so if the simulator lost a finger of the test (`e2e/lost_finger.py`); it stays red.
- `ci/walk.sh`, the parts of the design system.

A run by hand can walk only (`-f only=walk`), take a picture of every main screen (`-f only=screens`), build Release (`-f configuration=Release`), take the Kotlin
framework of an earlier run (`-f framework_from=<run>`), which saves most of the time when nothing in
`apps/android` changed, and links the app for a phone.
