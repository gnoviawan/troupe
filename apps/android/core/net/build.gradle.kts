plugins {
    alias(libs.plugins.troupe.android.library)
}

dependencies {
    api(project(":core:model"))
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.okhttp)
}
