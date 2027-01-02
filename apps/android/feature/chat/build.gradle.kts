plugins {
    alias(libs.plugins.troupe.android.feature)
    alias(libs.plugins.troupe.android.screenshots)
}

// The formula library's classes are Java 21's, and only the unit tests load them as they are.
tasks.withType<Test>().configureEach {
    // Every picture and layout test shares one process, and the default of 512 MB runs out.
    maxHeapSize = "1g"
    javaLauncher.set(project.extensions.getByType<JavaToolchainService>().launcherFor { languageVersion.set(JavaLanguageVersion.of(21)) })
}

dependencies {
    // The engine of the cards in replies; its types are in what the app hands a chat.
    api(project(":core:cards"))
    // BackHandler for the new chat launcher, the actions sheet, select mode and the fullscreen table.
    implementation(libs.androidx.activity.compose)
    // FileProvider and ContextCompat for the composer's Camera tile.
    implementation(libs.androidx.core.ktx)
    // Formulas in the text of a card.
    implementation(libs.latex.renderer)
    runtimeOnly(libs.latex.fonts.katex)
}
