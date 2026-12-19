package dev.usetroupe.android.core.model

import java.io.File

private val fixturesDir: File by lazy {
    val path = System.getProperty("troupe.fixtures")
        ?: error("system property troupe.fixtures is not set (see core/model/build.gradle.kts)")
    File(path).also { check(it.isDirectory) { "fixtures directory $it does not exist" } }
}

actual fun readFixture(file: String): String = File(fixturesDir, file).readText()
