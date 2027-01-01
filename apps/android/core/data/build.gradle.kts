plugins {
    alias(libs.plugins.troupe.kmp.android.library)
    alias(libs.plugins.troupe.kmp.room)
}

kotlin {
    android {
        // The manifest's backup rules point at res/xml in this module.
        androidResources { enable = true }
        withHostTest {
            isIncludeAndroidResources = true
            isReturnDefaultValues = true
        }
    }

    sourceSets {
        commonMain.dependencies {
            api(project(":core:model"))
            // Public API: SavedHost exposes ConnectRoute, StoredConnectSession exposes ConnectUser.
            api(project(":core:net"))
            implementation(libs.androidx.room.runtime)
            implementation(libs.androidx.datastore.preferences.core)
            implementation(libs.atomicfu)
        }
        androidMain.dependencies {
            implementation(libs.androidx.datastore.preferences)
            // ProcessLifecycleOwner: the session manager's foreground/background signal.
            implementation(libs.androidx.lifecycle.process)
        }
        iosMain.dependencies {
            // The phone's own SQLite, as on Android. What links this needs `-lsqlite3`.
            implementation(libs.androidx.sqlite.framework)
            implementation(libs.okio)
        }
        // Created by withHostTest above, so it is configured here rather than in the convention.
        getByName("androidHostTest").dependencies {
            implementation(libs.kotlin.test.junit)
            implementation(libs.junit)
            implementation(libs.robolectric)
        }
        // The Keychain, CoreFoundation and Foundation bindings take C pointers.
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
    }
}

// Room exports its schema next to the module. The Android and iOS processors read the same
// entities, so they write the same file.
ksp {
    arg("room.schemaLocation", "$projectDir/schemas")
}

dependencies {
    add("kspAndroid", libs.androidx.room.compiler)
    add("kspIosArm64", libs.androidx.room.compiler)
    add("kspIosSimulatorArm64", libs.androidx.room.compiler)
    // The migration test builds a v1 database from a test-only @Database.
    add("kspAndroidHostTest", libs.androidx.room.compiler)
}

// The Keychain tests need the booted simulator's securityd: a standalone spawn (the default) has
// no keychain (errSecNotAvailable). The simulator reads a binary's entitlements from its
// `__TEXT,__entitlements` section, as Xcode writes for simulator builds; without a keychain
// access group every SecItem call returns errSecMissingEntitlement.
tasks.withType<org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeSimulatorTest>().configureEach {
    standalone.set(false)
}
kotlin.iosSimulatorArm64 {
    binaries.withType<org.jetbrains.kotlin.gradle.plugin.mpp.TestExecutable>().configureEach {
        linkerOpts("-sectcreate", "__TEXT", "__entitlements", file("src/iosTest/test.entitlements").absolutePath)
        linkerOpts("-lsqlite3")
    }
}
