// The module list is fixed so parallel units never edit this file: add code inside an
// existing module instead of adding a module. (`:baselineprofile` and `:macrobenchmark` are
// device-only test modules, added by the perf harness unit.)
pluginManagement {
    includeBuild("build-logic")
    repositories {
        google()
        // Google's mirror of Maven Central goes first: Central answers CI runners with 429.
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        maven("https://maven-central.storage-download.googleapis.com/maven2/")
        mavenCentral()
    }
}

rootProject.name = "troupe-android"

include(
    ":app",
    ":core:model",
    ":core:net",
    // The terminal emulator and `/terminal/ws` client (U07a); KMP so the iOS app shares it.
    ":core:terminal",
    // The engine for the cards an agent writes in a reply; KMP so the iOS app shares it.
    ":core:cards",
    ":core:data",
    ":core:design",
    // The screens and the start of the iPhone app, as the framework that apps/ios links.
    ":shared",
    ":feature:hosts",
    ":feature:projects",
    ":feature:chat",
    ":feature:settings",
    // Device-only test modules: they drive the app APK, nothing depends on them but `:app`'s
    // baseline profile.
    ":baselineprofile",
    ":macrobenchmark",
)
