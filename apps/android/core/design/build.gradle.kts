import org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeTest

plugins {
    alias(libs.plugins.troupe.kmp.compose)
    alias(libs.plugins.troupe.kmp.screenshots)
}

kotlin {
    android {
        // Fonts in res/font, agent logos in assets. The iPhone app carries the same two folders.
        androidResources { enable = true }
    }

    sourceSets {
        commonMain.dependencies {
            implementation(libs.androidx.collection)
        }
        androidMain.dependencies {
            // BackHandler for sheets and modals.
            implementation(libs.androidx.activity.compose)
            // Agent logos are SVG text (bundled assets and the host's overlay).
            implementation(libs.androidsvg)
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
            languageSettings.optIn("kotlinx.cinterop.BetaInteropApi")
        }
    }
}

// A test binary is no app, so the iOS tests read the logos from the sources.
tasks.withType<KotlinNativeTest>().configureEach {
    val files = file("src/androidMain")
    inputs.dir(files).withPropertyName("designFiles").withPathSensitivity(PathSensitivity.RELATIVE)
    environment("SIMCTL_CHILD_TROUPE_DESIGN_FILES", files.absolutePath)
    environment("TROUPE_DESIGN_FILES", files.absolutePath)
}
