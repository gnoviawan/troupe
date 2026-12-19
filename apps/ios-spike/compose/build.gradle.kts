plugins {
    // Already on the classpath through build-logic, so no versions here.
    id("org.jetbrains.kotlin.multiplatform")
    id("org.jetbrains.kotlin.plugin.compose")
}

kotlin {
    iosSimulatorArm64 {
        binaries.framework {
            baseName = "TroupeCompose"
            isStatic = false
        }
    }
    sourceSets.commonMain.dependencies {
        implementation(project(":shared"))
        implementation(libs.kotlinx.coroutines.core)
        implementation(libs.compose.mp.runtime)
        implementation(libs.compose.mp.foundation)
        implementation(libs.compose.mp.ui)
        implementation(libs.compose.mp.material3)
    }
}
