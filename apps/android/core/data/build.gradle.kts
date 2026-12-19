plugins {
    alias(libs.plugins.troupe.android.library)
}

dependencies {
    api(project(":core:model"))
    implementation(project(":core:net"))
}
