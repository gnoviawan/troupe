plugins {
    alias(libs.plugins.troupe.android.feature)
    alias(libs.plugins.troupe.android.screenshots)
}

dependencies {
    // Composer: BackHandler for the full-screen new chat launcher.
    implementation(libs.androidx.activity.compose)
}
