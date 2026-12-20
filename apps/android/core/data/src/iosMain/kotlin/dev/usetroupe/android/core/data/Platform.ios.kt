package dev.usetroupe.android.core.data

import kotlin.time.TimeSource
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized
import platform.Foundation.*

internal actual fun epochMillis(): Long = (NSDate().timeIntervalSince1970 * 1000).toLong()

private val monotonicOrigin = TimeSource.Monotonic.markNow()

internal actual fun monotonicMillis(): Long = monotonicOrigin.elapsedNow().inWholeMilliseconds

internal actual fun randomUuid(): String = NSUUID().UUIDString.lowercase()

internal actual fun parseUriParts(raw: String): UriParts? {
    val components = NSURLComponents.componentsWithString(raw) ?: return null
    val user = components.percentEncodedUser
    val userInfo = if (user == null) null else components.percentEncodedPassword?.let { "$user:$it" } ?: user
    val host = components.host?.let { if (':' in it && !it.startsWith('[')) "[$it]" else it }
    return UriParts(components.scheme, userInfo, host, components.port?.intValue ?: -1)
}

// Not NSLog: Kotlin strings passed through its C varargs are not NSString objects, and the
// `%@` formatter crashed the process on the first warning.
internal actual fun platformWarn(tag: String, message: String, throwable: Throwable?) {
    val line = if (throwable == null) message else "$message: $throwable"
    println("W/$tag: $line")
}

internal actual class ConcurrentMap<K : Any, V : Any> actual constructor() {
    private val lock = SynchronizedObject()
    private val map = HashMap<K, V>()

    actual operator fun get(key: K): V? = synchronized(lock) { map[key] }

    actual operator fun set(key: K, value: V) {
        synchronized(lock) { map[key] = value }
    }

    actual fun remove(key: K): V? = synchronized(lock) { map.remove(key) }

    actual fun computeIfAbsent(key: K, create: (K) -> V): V = synchronized(lock) { map.getOrPut(key) { create(key) } }
}

internal actual fun simpleNameOf(value: Any): String = value::class.simpleName.orEmpty()
