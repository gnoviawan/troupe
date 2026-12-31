package dev.usetroupe.android.core.model.platform

import kotlinx.cinterop.ExperimentalForeignApi
import platform.posix.CLOCK_MONOTONIC_RAW
import platform.posix.CLOCK_UPTIME_RAW
import platform.posix.clock_gettime_nsec_np

@OptIn(ExperimentalForeignApi::class)
actual fun uptimeMillis(): Long = (clock_gettime_nsec_np(CLOCK_UPTIME_RAW.toUInt()) / 1_000_000uL).toLong()

@OptIn(ExperimentalForeignApi::class)
actual fun elapsedRealtime(): Long = (clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW.toUInt()) / 1_000_000uL).toLong()
