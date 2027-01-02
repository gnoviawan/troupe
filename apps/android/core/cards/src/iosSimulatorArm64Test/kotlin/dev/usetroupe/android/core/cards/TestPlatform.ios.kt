package dev.usetroupe.android.core.cards

import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.toKString
import platform.Foundation.NSFileManager
import platform.Foundation.NSString
import platform.Foundation.NSThread
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.stringWithContentsOfFile
import platform.darwin.DISPATCH_TIME_FOREVER
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.posix.getenv
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/** The simulator process reads the host path that `simctl spawn` passes as `SIMCTL_CHILD_TROUPE_CARDS_FIXTURES`. */
@OptIn(ExperimentalForeignApi::class)
private val fixtures: String by lazy {
    getenv("TROUPE_CARDS_FIXTURES")?.toKString() ?: error("TROUPE_CARDS_FIXTURES is not set (see core/cards/build.gradle.kts)")
}

@OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)
actual fun readFixture(file: String): String =
    NSString.stringWithContentsOfFile("$fixtures/$file", NSUTF8StringEncoding, null) ?: error("cannot read fixture $fixtures/$file")

actual fun fixtureFiles(): List<String> = NSFileManager.defaultManager.subpathsAtPath(fixtures).orEmpty().map { it.toString() }

actual fun onSmallStack(work: () -> Unit) {
    var failure: Throwable? = null
    val done = dispatch_semaphore_create(0)
    val thread = NSThread {
        failure = runCatching(work).exceptionOrNull()
        dispatch_semaphore_signal(done)
    }
    thread.stackSize = 512uL * 1024uL
    thread.start()
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER)
    failure?.let { throw it }
}

actual val platformName: String = "the iOS simulator"

/** A debug build is not optimised: the slowest card takes 27 s on a busy runner, and the whole test 3 s on the JVM. */
actual val hostileLimit: Duration = 90.seconds
