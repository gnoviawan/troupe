plugins {
    alias(libs.plugins.troupe.android.feature)
    alias(libs.plugins.troupe.android.screenshots)
}

dependencies {
    // BackHandler for the new chat launcher, the actions sheet, select mode and the fullscreen table.
    implementation(libs.androidx.activity.compose)
    // FileProvider and ContextCompat for the composer's Camera tile.
    implementation(libs.androidx.core.ktx)
}
