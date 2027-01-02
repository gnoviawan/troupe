package dev.usetroupe.android.core.cards

import java.io.File
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

private val fixtures: File by lazy {
    val path = System.getProperty("troupe.cards.fixtures") ?: error("troupe.cards.fixtures is not set (see core/cards/build.gradle.kts)")
    File(path).also { check(it.isDirectory) { "fixtures directory $it does not exist" } }
}

actual fun readFixture(file: String): String = File(fixtures, file).readText()

actual fun fixtureFiles(): List<String> = fixtures.walk().filter { it.isFile }.map { it.relativeTo(fixtures).invariantSeparatorsPath }.toList()

actual fun onSmallStack(work: () -> Unit) {
    var failure: Throwable? = null
    val thread = Thread(null, { failure = runCatching(work).exceptionOrNull() }, "small-stack", 512L * 1024)
    thread.start()
    thread.join()
    failure?.let { throw it }
}

actual val platformName: String = "the JVM ${System.getProperty("java.version")} on ${System.getProperty("os.name")}"

actual val hostileLimit: Duration = 20.seconds
