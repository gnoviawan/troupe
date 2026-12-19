plugins {
    `java-library`
    alias(libs.plugins.troupe.jvm.library)
}

dependencies {
    // Payload types expose JsonElement, so consumers compile against kotlinx-serialization-json.
    api(libs.kotlinx.serialization.json)
}

// The golden tests decode the contract crate's recorded frames in place.
val protocolFixtures: File = rootProject.file("../../crates/troupe-protocol/fixtures")

tasks.named<Test>("test") {
    inputs.dir(protocolFixtures).withPropertyName("protocolFixtures").withPathSensitivity(PathSensitivity.RELATIVE)
    systemProperty("troupe.fixtures", protocolFixtures.absolutePath)
}
