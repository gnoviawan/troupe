import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.dsl.CommonExtension
import com.android.build.api.dsl.LibraryExtension
import org.gradle.api.JavaVersion
import org.gradle.api.Plugin
import org.gradle.api.Project
import org.gradle.api.artifacts.MinimalExternalModuleDependency
import org.gradle.api.artifacts.VersionCatalogsExtension
import org.gradle.api.provider.Provider
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.dependencies
import org.gradle.kotlin.dsl.findByType
import org.gradle.kotlin.dsl.getByType
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.dsl.KotlinAndroidProjectExtension
import org.jetbrains.kotlin.gradle.dsl.KotlinJvmProjectExtension

object TroupeBuild {
    const val COMPILE_SDK = 37
    const val COMPILE_SDK_MINOR = 2
    const val TARGET_SDK = 37
    const val MIN_SDK = 26
    const val JDK = 17
    const val NAMESPACE_ROOT = "dev.usetroupe.android"
}

private fun Project.lib(alias: String): Provider<MinimalExternalModuleDependency> =
    extensions.getByType<VersionCatalogsExtension>().named("libs").findLibrary(alias).get()

/** `:core:design` -> `dev.usetroupe.android.core.design`. */
private fun Project.troupeNamespace(): String =
    TroupeBuild.NAMESPACE_ROOT + path.replace(":", ".").replace("-", "")

private fun Project.android(block: CommonExtension.() -> Unit) {
    val android: CommonExtension =
        extensions.findByType<ApplicationExtension>() ?: extensions.getByType<LibraryExtension>()
    android.block()
}

private fun CommonExtension.configureAndroidCommon() {
    compileSdk {
        version = release(TroupeBuild.COMPILE_SDK) { minorApiLevel = TroupeBuild.COMPILE_SDK_MINOR }
    }
    defaultConfig.minSdk = TroupeBuild.MIN_SDK
    compileOptions.sourceCompatibility = JavaVersion.VERSION_17
    compileOptions.targetCompatibility = JavaVersion.VERSION_17
    testOptions.unitTests.isReturnDefaultValues = true
    lint.abortOnError = true
    lint.checkDependencies = false
    // Version bumps are deliberate catalog edits, not lint failures.
    lint.disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion")
}

private fun Project.configureKotlinAndroid() {
    extensions.configure<KotlinAndroidProjectExtension> {
        jvmToolchain(TroupeBuild.JDK)
        compilerOptions.jvmTarget.set(JvmTarget.JVM_17)
    }
}

/** `troupe.jvm.library`: pure Kotlin/JVM with kotlinx.serialization (`:core:model`). */
class TroupeJvmLibraryPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("org.jetbrains.kotlin.jvm")
        pluginManager.apply("org.jetbrains.kotlin.plugin.serialization")
        extensions.configure<KotlinJvmProjectExtension> {
            jvmToolchain(TroupeBuild.JDK)
            compilerOptions.jvmTarget.set(JvmTarget.JVM_17)
        }
        dependencies {
            add("implementation", lib("kotlinx-serialization-json"))
            add("testImplementation", lib("junit"))
        }
        // CI runs one task name across every module; a JVM module's tests answer to it too.
        tasks.register("testDebugUnitTest") { dependsOn("test") }
    }
}

/** `troupe.android.library`: an Android library without Compose (`:core:net`, `:core:data`). */
class TroupeAndroidLibraryPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("com.android.library")
        pluginManager.apply("org.jetbrains.kotlin.plugin.serialization")
        extensions.configure<LibraryExtension> {
            configureAndroidCommon()
            namespace = troupeNamespace()
        }
        configureKotlinAndroid()
        dependencies {
            add("implementation", lib("kotlinx-coroutines-android"))
            add("testImplementation", lib("junit"))
            add("testImplementation", lib("kotlinx-coroutines-test"))
        }
    }
}

/** `troupe.android.compose`: Compose on top of an Android library or application module. */
class TroupeAndroidComposePlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("org.jetbrains.kotlin.plugin.compose")
        android { buildFeatures.compose = true }
        dependencies {
            add("implementation", platform(lib("compose-bom")))
            add("implementation", lib("compose-ui"))
            add("implementation", lib("compose-foundation"))
            add("implementation", lib("compose-material3"))
            add("implementation", lib("compose-ui-tooling-preview"))
            add("debugImplementation", lib("compose-ui-tooling"))
        }
    }
}

/** `troupe.android.feature`: a Compose library that sees the core modules. */
class TroupeAndroidFeaturePlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("troupe.android.library")
        pluginManager.apply("troupe.android.compose")
        dependencies {
            add("implementation", project(":core:model"))
            add("implementation", project(":core:data"))
            add("implementation", project(":core:design"))
            add("implementation", lib("androidx-lifecycle-runtime-compose"))
        }
    }
}

/** `troupe.android.application`: the `:app` module. */
class TroupeAndroidApplicationPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("com.android.application")
        extensions.configure<ApplicationExtension> {
            configureAndroidCommon()
            namespace = TroupeBuild.NAMESPACE_ROOT
            defaultConfig.targetSdk = TroupeBuild.TARGET_SDK
        }
        configureKotlinAndroid()
        pluginManager.apply("troupe.android.compose")
        dependencies {
            add("implementation", lib("kotlinx-coroutines-android"))
            add("testImplementation", lib("junit"))
        }
    }
}

/**
 * `troupe.android.screenshots`: Roborazzi screenshot tests on Robolectric (JVM, no device).
 * `./gradlew testDebugUnitTest -Proborazzi.test.record=true` writes PNGs to
 * `build/outputs/roborazzi`.
 */
class TroupeAndroidScreenshotsPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("io.github.takahirom.roborazzi")
        android { testOptions.unitTests.isIncludeAndroidResources = true }
        dependencies {
            add("testImplementation", platform(lib("compose-bom")))
            add("testImplementation", lib("compose-ui-test-junit4"))
            add("debugImplementation", lib("compose-ui-test-manifest"))
            add("testImplementation", lib("robolectric"))
            add("testImplementation", lib("roborazzi"))
            add("testImplementation", lib("roborazzi-compose"))
        }
    }
}
