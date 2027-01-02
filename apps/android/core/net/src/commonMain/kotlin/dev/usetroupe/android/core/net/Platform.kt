package dev.usetroupe.android.core.net

import kotlinx.coroutines.CoroutineDispatcher

/** Wall-clock milliseconds since the Unix epoch. */
internal expect fun epochMillis(): Long

/** Monotonic milliseconds from an arbitrary origin, for intervals only. */
internal expect fun monotonicMillis(): Long

/** The dispatcher for blocking work such as a hardware-backed signature. */
internal expect val ioDispatcher: CoroutineDispatcher
