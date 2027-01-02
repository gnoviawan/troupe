package dev.usetroupe.android.core.net.log

import dev.usetroupe.android.core.net.epochMillis
import kotlin.concurrent.Volatile
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized

/**
 * The connection steps of every host, kept in memory so a user can paste them into a bug report
 * ("Copy connection log" in the Computers sheet) and mirrored to [sink]; the Android app points
 * that at logcat under [TAG].
 *
 * Callers log what happened (route chosen, relay status, handshake stage, auth result, close
 * code), never what a secret contained: no token, credential, grant, pairing code, key,
 * signature or ciphertext. [redact] runs on every line as a second guard.
 */
object ConnectionLog {
    const val TAG = "TroupeConn"

    /** Lines kept across all hosts; the oldest go first. */
    const val CAPACITY = 1_000

    private class Entry(val atMs: Long, val hostId: String?, val text: String)

    private val lock = SynchronizedObject()
    private val entries = ArrayDeque<Entry>()

    /** Where each line is mirrored; the app installs the platform log at start, tests a list. */
    @Volatile
    var sink: (String) -> Unit = {}

    @Volatile
    var clock: () -> Long = ::epochMillis

    /** Records one step for [hostId] (null for a step that names no host). */
    fun record(hostId: String?, message: String) {
        val text = redact(message)
        val entry = Entry(clock(), hostId, text)
        synchronized(lock) {
            entries.addLast(entry)
            while (entries.size > CAPACITY) entries.removeFirst()
        }
        runCatching { sink(if (hostId == null) text else "[$hostId] $text") }
    }

    /** The newest [limit] lines for [hostId] and for no host, oldest first, with UTC times. */
    fun lines(hostId: String?, limit: Int = 200): List<String> {
        val picked = synchronized(lock) {
            entries.filter { it.hostId == null || it.hostId == hostId }.takeLast(limit)
        }
        return picked.map { entry ->
            val host = entry.hostId?.let { " [$it]" }.orEmpty()
            "${utcTimeOfDay(entry.atMs)}$host ${entry.text}"
        }
    }

    fun clear() {
        synchronized(lock) { entries.clear() }
    }

    /** `HH:mm:ss.SSS` in UTC, as `SimpleDateFormat` prints it. */
    private fun utcTimeOfDay(epochMs: Long): String {
        val ms = epochMs.mod(DAY_MS)
        fun two(value: Long) = value.toString().padStart(2, '0')
        return "${two(ms / 3_600_000)}:${two(ms / 60_000 % 60)}:${two(ms / 1_000 % 60)}.${(ms % 1_000).toString().padStart(3, '0')}"
    }

    private const val DAY_MS = 86_400_000L

    private val SESSION_TOKEN = Regex("tcs_[A-Za-z0-9_.~-]+")
    private val BEARER = Regex("(?i)(bearer)\\s+\\S+")
    private val LONG_BLOB = Regex("[A-Za-z0-9_+=-]{40,}")

    /** Masks anything that looks like a session token, a bearer value or a long key or ciphertext blob. */
    fun redact(text: String): String = text
        .replace(SESSION_TOKEN, "tcs_<redacted>")
        .replace(BEARER, "$1 <redacted>")
        .replace(LONG_BLOB, "<redacted>")
}
