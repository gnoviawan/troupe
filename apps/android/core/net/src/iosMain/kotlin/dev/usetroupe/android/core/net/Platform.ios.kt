package dev.usetroupe.android.core.net

import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import platform.Foundation.*

internal actual fun epochMillis(): Long = (NSDate().timeIntervalSince1970 * 1_000).toLong()

private val monotonicOrigin = TimeSource.Monotonic.markNow()

internal actual fun monotonicMillis(): Long = monotonicOrigin.elapsedNow().inWholeMilliseconds

internal actual val ioDispatcher: CoroutineDispatcher get() = Dispatchers.IO
