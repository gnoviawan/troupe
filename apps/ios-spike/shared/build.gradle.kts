plugins {
    alias(libs.plugins.troupe.kmp.library)
    alias(libs.plugins.skie)
}

// The Android transcript's markdown parser, compiled for iOS from the Android source tree as is.
// FilePaths.kt is the one file left out: its percent decoder uses java.nio, so this module
// carries a common port of it (src/commonMain/.../markdown/FilePaths.kt).
val androidMarkdown = tasks.register<Sync>("androidMarkdown") {
    from("../../android/feature/chat/src/main/kotlin/dev/usetroupe/android/feature/chat/transcript/markdown") {
        include("MarkdownAst.kt", "MarkdownApi.kt", "BlockParser.kt", "InlineParser.kt", "Converter.kt")
    }
    into(layout.buildDirectory.dir("generated/androidMarkdown"))
}

kotlin {
    iosSimulatorArm64 {
        binaries.framework {
            baseName = "TroupeCore"
            isStatic = false
        }
    }
    sourceSets.commonMain {
        kotlin.srcDir(androidMarkdown)
        dependencies {
            implementation(project(":core:model"))
            implementation(libs.kotlinx.coroutines.core)
            // `@Immutable` on the markdown AST; the annotation artifact alone, not the Compose runtime.
            implementation(libs.androidx.compose.runtime.annotation)
        }
    }
}

skie {
    analytics {
        disableUpload.set(true)
    }
}
