plugins {
    alias(libs.plugins.troupe.kmp.library)
}

kotlin {
    sourceSets.commonMain.dependencies {
        // A tool call's arguments and its answer are JsonElement, so callers compile against it.
        api(libs.kotlinx.serialization.json)
    }
}
