package dev.usetroupe.android.core.data

import android.util.Log
import java.net.URI
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

internal actual fun epochMillis(): Long = System.currentTimeMillis()

internal actual fun monotonicMillis(): Long = System.nanoTime() / 1_000_000

internal actual fun randomUuid(): String = UUID.randomUUID().toString()

internal actual fun parseUriParts(raw: String): UriParts? {
    val uri = try {
        URI(raw)
    } catch (_: Exception) {
        return null
    }
    return UriParts(uri.scheme, uri.rawUserInfo, uri.host, uri.port)
}

internal actual fun platformWarn(tag: String, message: String, throwable: Throwable?) {
    if (throwable == null) Log.w(tag, message) else Log.w(tag, message, throwable)
}

internal actual class ConcurrentMap<K : Any, V : Any> actual constructor() {
    private val map = ConcurrentHashMap<K, V>()

    actual operator fun get(key: K): V? = map[key]

    actual operator fun set(key: K, value: V) {
        map[key] = value
    }

    actual fun remove(key: K): V? = map.remove(key)

    actual fun computeIfAbsent(key: K, create: (K) -> V): V = map.computeIfAbsent(key) { create(it) }
}

internal actual fun simpleNameOf(value: Any): String = value.javaClass.simpleName
