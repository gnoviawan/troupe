package dev.usetroupe.android.core.model

import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.toKString
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.stringWithContentsOfFile
import platform.posix.getenv

/** The simulator process reads the host path that `simctl spawn` passes as `SIMCTL_CHILD_TROUPE_FIXTURES`. */
@OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)
actual fun readFixture(file: String): String {
    val dir = getenv("TROUPE_FIXTURES")?.toKString()
        ?: error("TROUPE_FIXTURES is not set (see core/model/build.gradle.kts)")
    return NSString.stringWithContentsOfFile("$dir/$file", NSUTF8StringEncoding, null)
        ?: error("cannot read fixture $dir/$file")
}
