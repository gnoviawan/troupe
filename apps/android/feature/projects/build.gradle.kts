plugins {
    alias(libs.plugins.troupe.android.feature)
    alias(libs.plugins.troupe.android.screenshots)
}

dependencies {
    // BackHandler for the drawer overlay and the sheets above it.
    implementation(libs.androidx.activity.compose)
    // The Terminal tab draws `:core:terminal` screens (cells, cursor, keys).
    implementation(project(":core:terminal"))
}
