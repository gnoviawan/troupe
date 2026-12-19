// The K0 spike build: the Android app's :core:model plus two iOS frameworks over it.
// It borrows the Android build's convention plugins and version catalog, so both builds
// compile :core:model with the same Kotlin and the same rules.
pluginManagement {
    includeBuild("../android/build-logic")
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.PREFER_SETTINGS)
    repositories {
        google()
        mavenCentral()
    }
    versionCatalogs {
        create("libs") { from(files("../android/gradle/libs.versions.toml")) }
    }
}

rootProject.name = "troupe-ios-spike"

include(":core:model")
project(":core").projectDir = file("../android/core")
project(":core:model").projectDir = file("../android/core/model")

// Variant A: the shared store and fake host, exported to Swift through SKIE as TroupeCore.
include(":shared")
// Variant B: the same screens in Compose Multiplatform, exported as TroupeCompose.
include(":compose")
