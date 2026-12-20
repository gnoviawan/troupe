# AGENTS.md for the Android app

The native Android client: Kotlin, Jetpack Compose, one activity, minSdk 26, JDK 17 toolchain. It lives on the `feat/android` integration branch. The root `AGENTS.md` still applies, with the differences below. `README.md` in this directory has the module table, the build commands and the staging and performance setup.

## Branches and PRs

- Unit PRs target `feat/android`, or the PR below them in a stack. Nothing from this directory goes to `dev` until the owner says Android is done.
- The root rule that every feature ships in Rune does not apply here. This app is its own client.

## Parity target

- Screens follow the approved redesign mockup (https://troupe-android-redesign.pages.dev) for every screen it covers; `docs/design` wins where the two disagree. The PWA's mobile layout in `src/renderer/` stays the reference for wire behaviour and for screens the mockup does not cover. Treat that code as a read-only reference.
- Behavior stays Android-native: system and predictive back, IME insets, TalkBack semantics, 48 dp touch targets and font scaling.
- UI changes show screenshots of the Android app next to the matching mockup screen (or the PWA, for an uncovered screen) at 412x915.

## Wire protocol

- The server and `crates/troupe-protocol/` (schema and `fixtures/`) are the truth for every frame. The Rune client in `apps/rune/crates/client/` and `apps/rune/crates/model/` is the cleanest typed reference.
- Never invent a frame or a field. Cite the source file for each wire shape the code reads or writes.
- Never trust the order of the routes Connect's `/v1/fleet` returns. It can list a tunnel route before the relay even when the host runs no tunnel.
- Reconnect, resubscribe and resend paths must converge to the same state when they run twice.

## Code

- The module list in `settings.gradle.kts` is fixed. Add code inside an existing module.
- Package root is `dev.usetroupe.android`.
- Every dependency coordinate lives in `gradle/libs.versions.toml`.
- Keep blocking I/O and heavy work off the main thread. A coroutine scope must not outlive its owner, and a flow collector must stop with its lifecycle.
- Read Compose state in the narrowest scope that needs it. Lazy lists use stable keys.
- Secrets (tokens, grants, pairing codes, device keys) live in Keystore-backed storage (Keychain on iOS) in `:core:data`. They never reach logs, crash reports, screenshots or plain `SharedPreferences`.
- Log connection steps through `ConnectionLog` in `:core:net`. Log what happened (route, status, stage, close code), never what a secret contained.

## Proof

- GitHub CI (`.github/workflows/android.yml`) is the build and test gate. It builds the debug and staging APKs, runs unit and Roborazzi screenshot tests and runs Android lint, and uploads `app-debug-apk`, `app-staging-apk`, `screenshots` and `reports`.
- CI screenshots do not prove a flow works on a phone. The first device test found a dead tap target and a route stuck connecting that no screenshot showed. A change to sign-in, connection or navigation needs an emulator or device run in the PR.
- Performance claims use `.github/workflows/android-perf.yml`. Emulator numbers are relative baselines, not phone timings.
