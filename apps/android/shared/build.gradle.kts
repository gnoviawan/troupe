import org.jetbrains.kotlin.gradle.plugin.KotlinPlatformType
import org.jetbrains.kotlin.gradle.plugin.mpp.KotlinNativeTarget

plugins {
    alias(libs.plugins.troupe.kmp.feature)
    alias(libs.plugins.troupe.kmp.screenshots)
}

kotlin {
    android {}

    listOf(iosArm64(), iosSimulatorArm64()).forEach { target ->
        target.binaries.framework {
            // What apps/ios links. Its Xcode build calls embedAndSignAppleFrameworkForXcode.
            baseName = "TroupeShared"
            isStatic = true
            binaryOption("bundleId", "dev.usetroupe.ios.shared")
        }
    }

    sourceSets {
        commonMain.dependencies {
            implementation(project(":core:net"))
            implementation(project(":core:cards"))
            implementation(project(":core:terminal"))
            implementation(project(":feature:hosts"))
            implementation(project(":feature:projects"))
            implementation(project(":feature:chat"))
            implementation(project(":feature:settings"))
            implementation(libs.androidx.collection)
            implementation(libs.androidx.lifecycle.viewmodel.compose)
            implementation(libs.androidx.navigation3.runtime)
            implementation(libs.cmp.navigation3.ui)
            // The app graph opens the database and the small stores itself.
            implementation(libs.androidx.room.runtime)
            implementation(libs.androidx.datastore.preferences.core)
        }
        androidMain.dependencies {
            implementation(libs.androidx.activity.compose)
            implementation(libs.androidx.navigation3.ui)
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
        // Created by the screenshot plugin.
        matching { it.name == "androidHostTest" }.configureEach {
            // Fakes of a computer, which the tests of `:app` use too.
            kotlin.srcDir("src/testShared/kotlin")
            dependencies { implementation(libs.okhttp) }
        }
    }
}

// The formula library's fonts, which an iPhone app has to carry itself: its build copies them from here.
val formulaFonts = configurations.create("formulaFonts") {
    isCanBeConsumed = false
    isTransitive = false
    attributes {
        attribute(Usage.USAGE_ATTRIBUTE, objects.named("kotlin-multiplatformresources"))
        attribute(KotlinPlatformType.attribute, KotlinPlatformType.native)
        attribute(KotlinNativeTarget.konanTargetAttribute, "ios_arm64")
    }
}
dependencies { formulaFonts(libs.latex.fonts.katex) }
tasks.register<Sync>("iosComposeResources") {
    from({ formulaFonts.map(::zipTree) })
    into(layout.buildDirectory.dir("compose-resources"))
}
