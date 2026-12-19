plugins {
    alias(libs.plugins.troupe.android.library)
    alias(libs.plugins.troupe.android.compose)
    alias(libs.plugins.troupe.android.screenshots)
}

dependencies {
    // BackHandler for sheets and modals.
    implementation(libs.androidx.activity.compose)
    // Agent logos are SVG text (bundled assets and the host's overlay).
    implementation(libs.androidsvg)
}
