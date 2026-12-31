package dev.usetroupe.android.core.model.platform

actual fun uptimeMillis(): Long = awake()

actual fun elapsedRealtime(): Long = sinceStart()

private val awake = phoneClock("uptimeMillis")
private val sinceStart = phoneClock("elapsedRealtime")

/** This module has no Android SDK to compile against, and `System.nanoTime` stands still while the phone sleeps. */
private fun phoneClock(name: String): () -> Long {
    val read = try {
        Class.forName("android.os.SystemClock").getMethod(name)
    } catch (_: ClassNotFoundException) {
        null
    }
    return { if (read != null) read.invoke(null) as Long else System.nanoTime() / 1_000_000 }
}
