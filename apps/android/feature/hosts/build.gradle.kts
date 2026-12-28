plugins {
    alias(libs.plugins.troupe.android.feature)
    alias(libs.plugins.troupe.android.screenshots)
}

android {
    // Scan QR needs the camera; the permission itself is declared in the module manifest.
    buildFeatures {
        buildConfig = false
    }
}

dependencies {
    // The permission launcher and camera lifecycle binding.
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.camera.core)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.mlkit.barcode.scanning)
    implementation(libs.zxing.core)
}
