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
    // ViewModels, lifecycle-aware collection, the process foreground signal.
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.process)
    // Custom Tabs for the Connect sign-in page.
    implementation(libs.androidx.browser)
    // The app graph opens the Room database, the DataStore files and the OkHttp sockets itself.
    implementation(libs.androidx.room.runtime)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.okhttp)
    implementation(libs.kotlinx.serialization.json)
    testImplementation(libs.kotlinx.coroutines.test)
}
