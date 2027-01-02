import org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeTest

plugins {
    alias(libs.plugins.troupe.kmp.library)
}

kotlin {
    sourceSets {
        commonMain.dependencies {
            api(project(":core:net"))
            implementation(libs.kotlinx.coroutines.core)
            implementation(libs.atomicfu)
        }
        jvmTest.dependencies {
            implementation(libs.kotlinx.coroutines.test)
            implementation(libs.okhttp)
        }
    }
}

// The emulator's golden tests replay the PTY recordings Rune's terminal model is checked
// against, in place; the frame tests decode the contract crate's recorded `/terminal/ws` frames.
val termFixtures: File = file("../../../rune/crates/term/tests/fixtures")
val protocolFixtures: File = file("../../../../crates/troupe-protocol/fixtures")

tasks.withType<AbstractTestTask>().configureEach {
    inputs.dir(termFixtures).withPropertyName("termFixtures").withPathSensitivity(PathSensitivity.RELATIVE)
    inputs.dir(protocolFixtures).withPropertyName("protocolFixtures").withPathSensitivity(PathSensitivity.RELATIVE)
}

tasks.named<Test>("jvmTest") {
    systemProperty("troupe.termFixtures", termFixtures.absolutePath)
    systemProperty("troupe.fixtures", protocolFixtures.absolutePath)
    // The live lane (android-e2e.yml `terminal-live`) points this at the server fixture's
    // control API; without it the live test is skipped.
    System.getenv("TROUPE_E2E_CONTROL")?.let { environment("TROUPE_E2E_CONTROL", it) }
    System.getenv("TROUPE_E2E_PORT")?.let { environment("TROUPE_E2E_PORT", it) }
}

tasks.withType<KotlinNativeTest>().configureEach {
    environment("SIMCTL_CHILD_TROUPE_FIXTURES", protocolFixtures.absolutePath)
    environment("TROUPE_FIXTURES", protocolFixtures.absolutePath)
}
