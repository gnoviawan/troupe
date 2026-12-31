plugins {
    alias(libs.plugins.troupe.kmp.feature)
    alias(libs.plugins.troupe.kmp.screenshots)
}

kotlin {
    android {}

    sourceSets {
        commonMain.dependencies {
            // The Terminal tab draws `:core:terminal` screens (cells, cursor, keys).
            implementation(project(":core:terminal"))
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
    }
}
