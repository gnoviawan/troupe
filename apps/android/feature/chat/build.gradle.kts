plugins {
    alias(libs.plugins.troupe.kmp.feature)
    alias(libs.plugins.troupe.kmp.screenshots)
}

kotlin {
    android {
        // The page that holds an agent's card, in res/raw. The iPhone app carries the same folder.
        androidResources { enable = true }
    }

    sourceSets {
        commonMain.dependencies {
            // The engine of the cards in replies; its types are in what the app hands a chat.
            api(project(":core:cards"))
            implementation(libs.androidx.collection)
            // Formulas in the text of a card.
            implementation(libs.latex.renderer)
            runtimeOnly(libs.latex.fonts.katex)
        }
        androidMain.dependencies {
            // The photo, file and camera pickers, and the questions for the camera and the microphone.
            implementation(libs.androidx.activity.compose)
            // FileProvider and ContextCompat for the composer's Camera tile.
            implementation(libs.androidx.core.ktx)
            implementation(libs.compose.ui.tooling.preview)
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
    }
}

// The formula library's classes are Java 21's, and only the unit tests load them as they are.
tasks.withType<Test>().configureEach {
    // Every picture and layout test shares one process, and the default of 512 MB runs out.
    maxHeapSize = "1g"
    javaLauncher.set(project.extensions.getByType<JavaToolchainService>().launcherFor { languageVersion.set(JavaLanguageVersion.of(21)) })
}

// A simulator test runs outside of the simulator's services unless told otherwise (`simctl spawn --standalone`).
// There iOS knows no file types and plays no sound.
tasks.withType<org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeSimulatorTest>().configureEach {
    standalone.set(false)
}
