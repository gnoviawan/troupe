package dev.usetroupe.android.core.model.platform

/** Milliseconds since the phone started, without the time it slept: `SystemClock.uptimeMillis`. Only differences mean anything. */
expect fun uptimeMillis(): Long

/** Milliseconds since the phone started, the time it slept too: `SystemClock.elapsedRealtime`. Only differences mean anything. */
expect fun elapsedRealtime(): Long
