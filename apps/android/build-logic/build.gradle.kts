plugins {
    `kotlin-dsl`
}

dependencies {
    // implementation, not compileOnly: every module then builds with exactly these plugin versions.
    implementation(libs.android.gradle.plugin)
    implementation(libs.kotlin.gradle.plugin)
    implementation(libs.compose.compiler.gradle.plugin)
    implementation(libs.kotlin.serialization.gradle.plugin)
    implementation(libs.roborazzi.gradle.plugin)
    implementation(libs.baselineprofile.gradle.plugin)
}

gradlePlugin {
    plugins {
        register("kmpLibrary") {
            id = "troupe.kmp.library"
            implementationClass = "TroupeKmpLibraryPlugin"
        }
        register("kmpAndroidLibrary") {
            id = "troupe.kmp.android.library"
            implementationClass = "TroupeKmpAndroidLibraryPlugin"
        }
        register("androidLibrary") {
            id = "troupe.android.library"
            implementationClass = "TroupeAndroidLibraryPlugin"
        }
        register("androidCompose") {
            id = "troupe.android.compose"
            implementationClass = "TroupeAndroidComposePlugin"
        }
        register("androidFeature") {
            id = "troupe.android.feature"
            implementationClass = "TroupeAndroidFeaturePlugin"
        }
        register("androidApplication") {
            id = "troupe.android.application"
            implementationClass = "TroupeAndroidApplicationPlugin"
        }
        register("androidBenchmark") {
            id = "troupe.android.benchmark"
            implementationClass = "TroupeAndroidBenchmarkPlugin"
        }
        register("androidScreenshots") {
            id = "troupe.android.screenshots"
            implementationClass = "TroupeAndroidScreenshotsPlugin"
        }
    }
}
