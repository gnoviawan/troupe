import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.dsl.CommonExtension
import com.android.build.api.dsl.KotlinMultiplatformAndroidLibraryTarget
import com.android.build.api.dsl.LibraryExtension
import com.android.build.api.dsl.TestExtension
import com.android.build.api.variant.TestAndroidComponentsExtension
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
import org.jetbrains.kotlin.compose.compiler.gradle.ComposeCompilerGradlePluginExtension
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.dsl.KotlinAndroidProjectExtension
import org.jetbrains.kotlin.gradle.dsl.KotlinMultiplatformExtension

object TroupeBuild {
    const val COMPILE_SDK = 37
    const val COMPILE_SDK_MINOR = 2
    const val TARGET_SDK = 37
    const val MIN_SDK = 26
    const val JDK = 17
    const val NAMESPACE_ROOT = "dev.usetroupe.android"

    /** `BaselineProfileRule` needs API 28; the app itself still runs on [MIN_SDK]. */
    const val BENCHMARK_MIN_SDK = 28

    /** The R8-minified, debug-signed build the phone tests run on; `.staging` installs beside debug. */
    const val STAGING = "staging"

    /** `-Ptroupe.composeReports=true` writes Compose stability reports to `build/compose_compiler`. */
    const val COMPOSE_REPORTS_PROPERTY = "troupe.composeReports"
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

private fun Project.writeComposeReports() {
    if (providers.gradleProperty(TroupeBuild.COMPOSE_REPORTS_PROPERTY).orNull != "true") return
    extensions.configure<ComposeCompilerGradlePluginExtension> {
        reportsDestination.set(layout.buildDirectory.dir("compose_compiler"))
        metricsDestination.set(layout.buildDirectory.dir("compose_compiler"))
    }
    // The one Android compile of a multiplatform module already runs for the debug APK, and one from the
    // build cache writes no reports.
    tasks.matching { it.name == "compileAndroidMain" }.configureEach {
        outputs.doNotCacheIf("a cached compile writes no Compose reports") { true }
    }
}

private fun Project.configureKotlinAndroid() {
    extensions.configure<KotlinAndroidProjectExtension> {
        jvmToolchain(TroupeBuild.JDK)
        compilerOptions.jvmTarget.set(JvmTarget.JVM_17)
    }
}

/**
 * `troupe.kmp.library`: Kotlin Multiplatform with kotlinx.serialization (`:core:model`, `:core:net`). The Android
 * modules consume its `jvm` target; the two iOS targets, a phone and the simulator, link only on a
 * macOS host, so on Linux CI their test tasks are skipped. Shared tests live in `commonTest` (kotlin.test), JVM-only ones in `jvmTest`.
 */
class TroupeKmpLibraryPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("org.jetbrains.kotlin.multiplatform")
        pluginManager.apply("org.jetbrains.kotlin.plugin.serialization")
        extensions.configure<KotlinMultiplatformExtension> {
            jvmToolchain(TroupeBuild.JDK)
            jvm { compilerOptions.jvmTarget.set(JvmTarget.JVM_17) }
            iosArm64()
            iosSimulatorArm64()
            // Platform primitives (security exceptions) are expect classes with JVM typealiases.
            compilerOptions.freeCompilerArgs.add("-Xexpect-actual-classes")
        }
        dependencies {
            add("commonMainImplementation", lib("kotlinx-serialization-json"))
            add("commonTestImplementation", lib("kotlin-test"))
            add("jvmTestImplementation", lib("junit"))
        }
        // CI runs one task name across every module; the JVM tests answer to it too.
        tasks.register("testDebugUnitTest") { dependsOn("jvmTest") }
    }
}

/**
 * `troupe.kmp.android.library`: Kotlin Multiplatform with an Android target and the two iOS ones
 * (`:core:data`, `:core:design`). The Android target comes from AGP's KMP library plugin
 * (`com.android.kotlin.multiplatform.library`) rather than `jvm()`, because the module ships
 * Android resources or needs the Android runtime of a library; the module's build file creates it with
 * `kotlin { android { ... } }` and this plugin fills in the SDK levels and namespace. Shared
 * tests live in `commonTest` (kotlin.test), Android-only ones in `androidHostTest`.
 */
class TroupeKmpAndroidLibraryPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("org.jetbrains.kotlin.multiplatform")
        pluginManager.apply("com.android.kotlin.multiplatform.library")
        pluginManager.apply("org.jetbrains.kotlin.plugin.serialization")
        // The KMP Android target has no lint tasks of its own; the standalone lint plugin adds them.
        pluginManager.apply("com.android.lint")
        extensions.configure<KotlinMultiplatformExtension> {
            jvmToolchain(TroupeBuild.JDK)
            targets.withType(KotlinMultiplatformAndroidLibraryTarget::class.java).configureEach {
                namespace = troupeNamespace()
                compileSdk {
                    version = release(TroupeBuild.COMPILE_SDK) { minorApiLevel = TroupeBuild.COMPILE_SDK_MINOR }
                }
                minSdk = TroupeBuild.MIN_SDK
            }
            iosArm64()
            iosSimulatorArm64()
            compilerOptions.freeCompilerArgs.add("-Xexpect-actual-classes")
        }
        dependencies {
            add("commonMainImplementation", lib("kotlinx-serialization-json"))
            add("commonMainImplementation", lib("kotlinx-coroutines-core"))
            add("commonTestImplementation", lib("kotlin-test"))
            add("commonTestImplementation", lib("kotlinx-coroutines-test"))
            add("androidMainImplementation", lib("kotlinx-coroutines-android"))
        }
        // CI runs one task name per check across every module; the Android host tests and
        // Android lint answer to them too.
        // A module without such tests has no `testAndroidHostTest`.
        tasks.register("testDebugUnitTest") { dependsOn(tasks.matching { it.name == "testAndroidHostTest" }) }
        tasks.register("lintDebug") { dependsOn("lint") }
    }
}

/** `troupe.kmp.room`: Room's processor, for the module that holds the database (`:core:data`). */
class TroupeKmpRoomPlugin : Plugin<Project> {
    override fun apply(target: Project) = target.pluginManager.apply("com.google.devtools.ksp")
}

/**
 * `troupe.kmp.compose`: `troupe.kmp.android.library` with Compose Multiplatform, for screens and parts that
 * Android and the iPhone draw from the same code (`:core:design`). On Android the `org.jetbrains.compose`
 * libraries stand for the androidx ones, which stay at the BOM's versions as in every other module.
 */
class TroupeKmpComposePlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("troupe.kmp.android.library")
        pluginManager.apply("org.jetbrains.kotlin.plugin.compose")
        writeComposeReports()
        dependencies {
            add("commonMainImplementation", lib("cmp-runtime"))
            add("commonMainImplementation", lib("cmp-ui"))
            add("commonMainImplementation", lib("cmp-foundation"))
            add("commonMainImplementation", lib("cmp-material3"))
            add("androidMainImplementation", platform(lib("compose-bom")))
        }
    }
}

/** `troupe.kmp.feature`: screens of both phones that see the core modules. */
class TroupeKmpFeaturePlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("troupe.kmp.compose")
        dependencies {
            add("commonMainImplementation", project(":core:model"))
            add("commonMainImplementation", project(":core:data"))
            add("commonMainImplementation", project(":core:design"))
            add("commonMainImplementation", lib("androidx-lifecycle-runtime-compose"))
        }
    }
}

/** `troupe.android.library`: an Android library without Compose, the base of `troupe.android.feature`. */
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
        writeComposeReports()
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

/**
 * `troupe.android.application`: the `:app` module. It also consumes the baseline profile
 * (`androidx.baselineprofile`), which adds the `benchmark<BuildType>` and `nonMinified<BuildType>`
 * build types the `troupe.android.benchmark` modules run against.
 */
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
        pluginManager.apply("androidx.baselineprofile")
        dependencies {
            add("implementation", lib("kotlinx-coroutines-android"))
            // Installs the baseline profile on sideloaded builds (no Play Store to do it).
            add("implementation", lib("androidx-profileinstaller"))
            add("testImplementation", lib("junit"))
        }
    }
}

/**
 * `troupe.android.benchmark`: a self-instrumenting test module that drives the `:app` APK
 * (`:baselineprofile`, `:macrobenchmark`). The baseline profile producer plugin gives it the
 * `nonMinified<BuildType>` and `benchmark<BuildType>` variants that match the app's; declaring
 * [TroupeBuild.STAGING] here is what makes it create the staging ones. Both modules share the
 * user journeys in `apps/android/benchmark-journeys`.
 */
class TroupeAndroidBenchmarkPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("com.android.test")
        extensions.configure<TestExtension> {
            configureAndroidCommon()
            namespace = troupeNamespace()
            defaultConfig.minSdk = TroupeBuild.BENCHMARK_MIN_SDK
            defaultConfig.targetSdk = TroupeBuild.TARGET_SDK
            defaultConfig.testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
            // CI runs on an emulator: its numbers are relative baselines, not device truth.
            defaultConfig.testInstrumentationRunnerArguments["androidx.benchmark.suppressErrors"] = "EMULATOR"
            buildTypes.maybeCreate(TroupeBuild.STAGING)
            targetProjectPath = ":app"
            experimentalProperties["android.experimental.self-instrumenting"] = true
        }
        configureKotlinAndroid()
        pluginManager.apply("androidx.baselineprofile")
        val journeys = rootProject.layout.projectDirectory.dir("benchmark-journeys/kotlin").asFile
        extensions.configure<TestAndroidComponentsExtension> {
            onVariants { variant ->
                variant.sources.kotlin?.addStaticSourceDirectory(journeys.relativeTo(projectDir).invariantSeparatorsPath)
            }
        }
        dependencies {
            add("implementation", lib("androidx-benchmark-macro-junit4"))
            add("implementation", lib("androidx-test-ext-junit"))
            add("implementation", lib("androidx-test-uiautomator"))
        }
    }
}

private const val SHARED_SCREEN_TESTS = "core/design/src/testShared/kotlin"

/** What a test that draws a screen on the JVM needs, on both kinds of module. */
private val SCREEN_TEST_LIBRARIES = listOf("junit", "compose-ui-test-junit4", "robolectric", "roborazzi", "roborazzi-compose")

/**
 * `troupe.kmp.screenshots`: `troupe.android.screenshots` for a `troupe.kmp.compose` module. The tests stand in
 * `androidHostTest`; the pictures go to the same folder and answer to the same task and property.
 */
class TroupeKmpScreenshotsPlugin : Plugin<Project> {
    override fun apply(target: Project): Unit = with(target) {
        pluginManager.apply("io.github.takahirom.roborazzi")
        extensions.configure<KotlinMultiplatformExtension> {
            targets.withType(KotlinMultiplatformAndroidLibraryTarget::class.java).configureEach {
                withHostTest {
                    isIncludeAndroidResources = true
                    isReturnDefaultValues = true
                }
            }
            // `withHostTest` above creates it, when the module's build file creates the Android target.
            sourceSets.matching { it.name == "androidHostTest" }.configureEach {
                kotlin.srcDir(rootProject.file(SHARED_SCREEN_TESTS))
                dependencies {
                    implementation(project.dependencies.platform(lib("compose-bom")))
                    SCREEN_TEST_LIBRARIES.forEach { implementation(lib(it)) }
                    implementation(lib("kotlin-test-junit"))
                    implementation(lib("compose-ui-test-manifest"))
                }
            }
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
        android {
            testOptions.unitTests.isIncludeAndroidResources = true
            // `Shifts.kt`: what moved on a screen, for the tests of every module that draws one.
            sourceSets.getByName("test").kotlin.srcDir(rootProject.file(SHARED_SCREEN_TESTS))
        }
        dependencies {
            add("testImplementation", platform(lib("compose-bom")))
            SCREEN_TEST_LIBRARIES.forEach { add("testImplementation", lib(it)) }
            add("debugImplementation", lib("compose-ui-test-manifest"))
        }
    }
}
