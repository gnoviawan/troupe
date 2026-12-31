plugins {
    alias(libs.plugins.troupe.android.application)
    alias(libs.plugins.troupe.android.screenshots)
}

// The staging build of a feat/android push or manual run is numbered by CI
// (.github/workflows/android.yml): versionCode 1000 + the workflow run number, versionName
// 0.1.0-staging.<run number>+<short commit>. Local and pull request builds pass none of these and
// keep versionCode 1 and 0.1.0-staging.
val ciVersionCode = providers.gradleProperty("troupe.versionCode").orNull?.toInt()
val ciBuildNumber = providers.gradleProperty("troupe.buildNumber").orNull
val ciCommit = providers.gradleProperty("troupe.commit").orNull

// The android-nightly staging APK is signed with one fixed staging key so each nightly installs over
// the last. CI decodes the key from repository secrets on feat/android pushes and manual runs; every
// other build has no key file and keeps the per-machine debug key.
val stagingKeystore = providers.environmentVariable("TROUPE_STAGING_KEYSTORE").orNull?.let(::file)?.takeIf { it.isFile }

android {
    defaultConfig {
        applicationId = "dev.usetroupe.android"
        versionCode = ciVersionCode ?: 1
        versionName = "0.1.0"
    }
    buildFeatures {
        buildConfig = true
    }
    // What the perf runs show on Home is tested like the rest of the app (`BenchHomeTest`).
    sourceSets.getByName("testDebug").kotlin.srcDir("src/fakeHost/kotlin/dev/usetroupe/android/bench")
    // Fakes of a computer, which the tests of `:shared` use too.
    sourceSets.getByName("test").kotlin.srcDir(project(":shared").file("src/testShared/kotlin"))
    if (stagingKeystore != null) {
        signingConfigs {
            create("staging") {
                storeFile = stagingKeystore
                storeType = "PKCS12"
                storePassword = providers.environmentVariable("TROUPE_STAGING_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("TROUPE_STAGING_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("TROUPE_STAGING_KEYSTORE_PASSWORD").get()
            }
        }
    }
    buildTypes {
        // What the phone should test: R8-minified and resource-shrunk like a release, not
        // debuggable, and installed beside the debug app. Signed with the fixed staging key when CI
        // provides it, otherwise with the debug key.
        create("staging") {
            isMinifyEnabled = true
            isShrinkResources = true
            isDebuggable = false
            applicationIdSuffix = ".staging"
            versionNameSuffix =
                if (ciBuildNumber != null && ciCommit != null) "-staging.$ciBuildNumber+$ciCommit" else "-staging"
            signingConfig = signingConfigs.getByName(if (stagingKeystore != null) "staging" else "debug")
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            matchingFallbacks += listOf("release")
        }
    }
}

baselineProfile {
    // One profile for every variant, committed at src/main/generated/baselineProfiles. CI
    // generates it on an emulator (.github/workflows/android-perf.yml); nothing builds it here.
    mergeIntoMain = true
    saveInSrc = true
    automaticGenerationDuringBuild = false
}

// The benchmark host: the `benchmark*` and `nonMinified*` build types the baseline profile plugin
// adds compile `src/fakeHost` (an in-app host serving a fixed large transcript); every other
// build type, release and staging included, compiles `src/liveHost`. Both define `createAppGraph`.
androidComponents {
    onVariants { variant ->
        val buildType = variant.buildType.orEmpty()
        val fake = buildType.startsWith("benchmark") || buildType.startsWith("nonMinified")
        variant.sources.kotlin?.addStaticSourceDirectory(if (fake) "src/fakeHost/kotlin" else "src/liveHost/kotlin")
    }
}

dependencies {
    // The app itself: its navigation, its screen models and the graph. Here is only what holds it on Android.
    implementation(project(":shared"))
    implementation(project(":core:model"))
    implementation(project(":core:net"))
    implementation(project(":core:data"))
    implementation(project(":core:design"))
    implementation(project(":feature:chat"))
    implementation(project(":feature:hosts"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    // ViewModels, lifecycle-aware collection, the process foreground signal.
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.process)
    // Custom Tabs for the Connect sign-in page.
    implementation(libs.androidx.browser)
    // What the shell hands the app graph: the Room database, the DataStore files and the OkHttp sockets.
    implementation(libs.androidx.room.runtime)
    implementation(libs.androidx.datastore.preferences)
    implementation(libs.okhttp)
    implementation(libs.kotlinx.serialization.json)
    // Push messages while the app is closed, and the receiver over Google Play services.
    implementation(libs.unifiedpush.connector) {
        // Only the crypto library's key downloader needs it, and nothing here calls that.
        exclude(group = "com.google.http-client")
    }
    implementation(libs.unifiedpush.embedded.fcm.distributor)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(project(":core:terminal"))
    testImplementation(project(":feature:projects"))
    "baselineProfile"(project(":baselineprofile"))
}
