package dev.usetroupe.android.notifications

import android.content.Context
import android.os.PowerManager

/**
 * Keeps a sleeping phone running for one push message, until it is closed or for ten seconds. The
 * push library lets its own lock go as soon as it has handed the message over.
 */
class KeepAwake(context: Context) : AutoCloseable {
    private val lock = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "troupe:push")
        .apply {
            setReferenceCounted(false)
            acquire(LIMIT_MS)
        }

    override fun close() = lock.release()

    private companion object {
        const val LIMIT_MS = 10_000L
    }
}
