package dev.usetroupe.android.core.data

/** Wall-clock milliseconds since the epoch. */
internal expect fun epochMillis(): Long

/** Milliseconds on a monotonic clock with an arbitrary origin: only differences mean anything. */
internal expect fun monotonicMillis(): Long

/** A random version 4 UUID in its lowercase 36-character form. */
internal expect fun randomUuid(): String

/** The parts of a URI reference that route normalization reads. [port] is -1 when absent. */
internal class UriParts(val scheme: String?, val rawUserInfo: String?, val host: String?, val port: Int)

/** Parses [raw] as a URI reference (`java.net.URI` on Android); null when it is not one. */
internal expect fun parseUriParts(raw: String): UriParts?

/** Writes a warning to the platform log under [tag]. */
internal expect fun platformWarn(tag: String, message: String, throwable: Throwable?)

/**
 * A map that is safe to read and write from several threads: `ConcurrentHashMap` on Android.
 * [computeIfAbsent] creates at most one value per key.
 */
internal expect class ConcurrentMap<K : Any, V : Any>() {
    operator fun get(key: K): V?

    operator fun set(key: K, value: V)

    fun remove(key: K): V?

    fun computeIfAbsent(key: K, create: (K) -> V): V
}

/** The simple class name of [value] as the platform prints it, for logs. */
internal expect fun simpleNameOf(value: Any): String
