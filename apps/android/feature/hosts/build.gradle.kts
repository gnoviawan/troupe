plugins {
    alias(libs.plugins.troupe.kmp.feature)
    alias(libs.plugins.troupe.kmp.screenshots)
}

kotlin {
    android {}

    sourceSets {
        androidMain.dependencies {
            // Scan QR: the permission launcher, the camera and its lifecycle. The manifest declares the permission.
            implementation(libs.androidx.core.ktx)
            implementation(libs.androidx.activity.compose)
            implementation(libs.androidx.camera.core)
            implementation(libs.androidx.camera.camera2)
            implementation(libs.androidx.camera.lifecycle)
            implementation(libs.androidx.camera.view)
            implementation(libs.mlkit.barcode.scanning)
            implementation(libs.zxing.core)
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
    }
}
