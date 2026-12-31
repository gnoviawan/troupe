import org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeTest

plugins {
    alias(libs.plugins.troupe.kmp.library)
}

kotlin {
    sourceSets.commonMain.dependencies {
        // Payload types expose JsonElement, so consumers compile against kotlinx-serialization-json.
        api(libs.kotlinx.serialization.json)
        // The common stand-ins for java.time, java.io and java.security: the screens use them directly.
        api(libs.kotlinx.datetime)
        api(libs.okio)
    }
}

// The golden tests decode the contract crate's recorded frames in place, on the JVM and on the
// iOS simulator alike.
val protocolFixtures: File = file("../../../../crates/troupe-protocol/fixtures")

tasks.withType<AbstractTestTask>().configureEach {
    inputs.dir(protocolFixtures).withPropertyName("protocolFixtures").withPathSensitivity(PathSensitivity.RELATIVE)
}

tasks.named<Test>("jvmTest") {
    systemProperty("troupe.fixtures", protocolFixtures.absolutePath)
}

tasks.withType<KotlinNativeTest>().configureEach {
    // `simctl spawn` hands a SIMCTL_CHILD_ variable to the simulator process without the prefix.
    environment("SIMCTL_CHILD_TROUPE_FIXTURES", protocolFixtures.absolutePath)
    environment("TROUPE_FIXTURES", protocolFixtures.absolutePath)
}
