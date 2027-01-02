import org.jetbrains.kotlin.gradle.targets.native.tasks.KotlinNativeTest

plugins {
    alias(libs.plugins.troupe.kmp.library)
}

/**
 * Writes the two component lists into the code. An iOS library has no resource files, and a JVM
 * string constant ends at 64 KB, so each list is a few strings put together.
 */
abstract class WriteCardLists : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val lists: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val into: DirectoryProperty

    @TaskAction
    fun write() {
        val code = lists.files.sortedBy { it.name }.joinToString("\n", prefix = "package dev.usetroupe.android.core.cards.lang\n\n") { file ->
            val name = file.nameWithoutExtension.uppercase() + "_JSON"
            val parts = file.readLines().joinToString("") { it.trim() }.chunked(16_000).joinToString("\n") { part ->
                val text = part.replace("\\", "\\\\").replace("\"", "\\\"").replace("$", "\\$")
                "    append(\"$text\")"
            }
            "internal val $name: String get() = buildString {\n$parts\n}\n"
        }
        into.file("CardLists.kt").get().asFile.writeText(code)
    }
}

val writeCardLists = tasks.register<WriteCardLists>("writeCardLists") {
    lists.from("lists/library.json", "lists/tool.json")
    into = layout.buildDirectory.dir("generated/cardLists")
}

kotlin {
    sourceSets.commonMain {
        kotlin.srcDir(writeCardLists)
        dependencies {
            // A tool call's arguments and its answer are JsonElement, so callers compile against it.
            api(libs.kotlinx.serialization.json)
        }
    }
}

// The recorded results that the common tests read, on the JVM and on the iOS simulator alike.
val cardFixtures: File = file("fixtures")

tasks.withType<AbstractTestTask>().configureEach {
    inputs.dir(cardFixtures).withPropertyName("cardFixtures").withPathSensitivity(PathSensitivity.RELATIVE)
}

tasks.named<Test>("jvmTest") {
    systemProperty("troupe.cards.fixtures", cardFixtures.absolutePath)
}

tasks.withType<KotlinNativeTest>().configureEach {
    // `simctl spawn` hands a SIMCTL_CHILD_ variable to the simulator process without the prefix.
    environment("SIMCTL_CHILD_TROUPE_CARDS_FIXTURES", cardFixtures.absolutePath)
    environment("TROUPE_CARDS_FIXTURES", cardFixtures.absolutePath)
}
