plugins {
    alias(libs.plugins.troupe.kmp.compose)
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
            implementation(project(":core:design"))
        }
        matching { it.name.startsWith("ios") }.configureEach {
            languageSettings.optIn("kotlinx.cinterop.ExperimentalForeignApi")
        }
    }
}
