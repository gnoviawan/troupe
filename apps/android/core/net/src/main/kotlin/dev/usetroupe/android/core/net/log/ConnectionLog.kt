package dev.usetroupe.android.core.net.log

import android.util.Log
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * The connection steps of every host, kept in memory so a user can paste them into a bug report
 * ("Copy connection log" in the Computers sheet) and mirrored to logcat under [TAG].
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

    private val entries = ArrayDeque<Entry>()

    /** Replaced in tests; production writes to logcat. */
    @Volatile
    var sink: (String) -> Unit = { line -> Log.i(TAG, line) }

    @Volatile
    var clock: () -> Long = System::currentTimeMillis

    /** Records one step for [hostId] (null for a step that names no host). */
    fun record(hostId: String?, message: String) {
        val text = redact(message)
        val entry = Entry(clock(), hostId, text)
        synchronized(entries) {
            entries.addLast(entry)
            while (entries.size > CAPACITY) entries.removeFirst()
        }
        runCatching { sink(if (hostId == null) text else "[$hostId] $text") }
    }

    /** The newest [limit] lines for [hostId] and for no host, oldest first, with UTC times. */
    fun lines(hostId: String?, limit: Int = 200): List<String> {
        val picked = synchronized(entries) {
            entries.filter { it.hostId == null || it.hostId == hostId }.takeLast(limit)
        }
        val format = SimpleDateFormat("HH:mm:ss.SSS", Locale.US).apply { timeZone = TimeZone.getTimeZone("UTC") }
        return picked.map { entry ->
            val host = entry.hostId?.let { " [$it]" }.orEmpty()
            "${format.format(Date(entry.atMs))}$host ${entry.text}"
        }
    }

    fun clear() {
        synchronized(entries) { entries.clear() }
    }

    private val SESSION_TOKEN = Regex("tcs_[A-Za-z0-9_.~-]+")
    private val BEARER = Regex("(?i)(bearer)\\s+\\S+")
    private val LONG_BLOB = Regex("[A-Za-z0-9_+=-]{40,}")

    /** Masks anything that looks like a session token, a bearer value or a long key or ciphertext blob. */
    fun redact(text: String): String = text
        .replace(SESSION_TOKEN, "tcs_<redacted>")
        .replace(BEARER, "$1 <redacted>")
        .replace(LONG_BLOB, "<redacted>")
}
