package dev.usetroupe.android.core.net

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers

internal actual fun epochMillis(): Long = System.currentTimeMillis()

internal actual fun monotonicMillis(): Long = System.nanoTime() / 1_000_000

internal actual val ioDispatcher: CoroutineDispatcher get() = Dispatchers.IO
