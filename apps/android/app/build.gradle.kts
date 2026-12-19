plugins {
    alias(libs.plugins.troupe.android.application)
    alias(libs.plugins.troupe.android.screenshots)
}

android {
    defaultConfig {
        applicationId = "dev.usetroupe.android"
        versionCode = 1
        versionName = "0.1.0"
    }
    buildFeatures {
        buildConfig = true
    }
}

dependencies {
    implementation(project(":core:model"))
    implementation(project(":core:net"))
    implementation(project(":core:data"))
    implementation(project(":core:design"))
    implementation(project(":feature:hosts"))
    implementation(project(":feature:projects"))
    implementation(project(":feature:chat"))
    implementation(project(":feature:settings"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.navigation3.runtime)
    implementation(libs.androidx.navigation3.ui)
}
