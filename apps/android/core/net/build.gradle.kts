plugins {
    alias(libs.plugins.troupe.kmp.library)
}

kotlin {
    sourceSets {
        commonMain.dependencies {
            api(project(":core:model"))
            implementation(libs.kotlinx.coroutines.core)
            implementation(libs.atomicfu)
        }
        jvmMain.dependencies {
            implementation(libs.okhttp)
        }
        jvmTest.dependencies {
            implementation(libs.kotlinx.coroutines.test)
            implementation(libs.mockwebserver3)
        }
        iosMain.dependencies {
            implementation(libs.cryptography.provider.cryptokit)
        }
    }
}
