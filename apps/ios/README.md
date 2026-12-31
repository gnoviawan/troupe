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

`.github/workflows/ios-app.yml` builds the app for the simulator and, unsigned, for a phone, runs the walk
and uploads its film and pictures as `ios-evidence`.
