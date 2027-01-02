package dev.usetroupe.android.feature.chat

/**
 * A small least-recently-used map from content to what was derived from it (parsed Markdown,
 * highlighted code, a line diff). A LazyColumn row loses its `remember`ed values when it scrolls
 * away or its key changes; this keeps the derived value for the same content across those, and
 * across the transcript and work mappings that ask for it again on every update.
 *
 * Thread-safe; [compute] runs outside the lock, so two threads may both compute a miss once.
 */
class ContentMemo<K : Any, V : Any>(private val capacity: Int) {
    private val entries = object : LinkedHashMap<K, V>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<K, V>?): Boolean = size > capacity
    }

    fun getOrPut(key: K, compute: () -> V): V {
        synchronized(entries) { entries[key] }?.let { return it }
        val value = compute()
        synchronized(entries) { entries[key] = value }
        return value
    }

    val size: Int get() = synchronized(entries) { entries.size }

    fun clear() = synchronized(entries) { entries.clear() }
}
