plugins {
    alias(libs.plugins.troupe.android.library)
    alias(libs.plugins.ksp)
}

android {
    testOptions.unitTests.isIncludeAndroidResources = true
}

// Room exports its schema next to the module (committed on the first build that runs the
// processor), so a later version bump has a v1 baseline to migrate from.
ksp {
    arg("room.schemaLocation", "$projectDir/schemas")
}

dependencies {
    api(project(":core:model"))
    // Public API: SavedHost exposes ConnectRoute, StoredConnectSession exposes ConnectUser.
    api(project(":core:net"))
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.androidx.room.runtime)
    // ProcessLifecycleOwner: the session manager's foreground/background signal.
    implementation(libs.androidx.lifecycle.process)
    ksp(libs.androidx.room.compiler)
    // The migration test builds a v1 database from a test-only @Database.
    kspTest(libs.androidx.room.compiler)
    testImplementation(libs.robolectric)
}
