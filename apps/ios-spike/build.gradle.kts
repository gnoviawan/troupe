// Load every plugin once, at the root, so the Kotlin Gradle plugin that build-logic brings is the
// one SKIE and the Compose compiler see.
plugins {
    alias(libs.plugins.troupe.kmp.library) apply false
    alias(libs.plugins.skie) apply false
}
