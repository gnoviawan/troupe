package dev.usetroupe.android.feature.chat

import androidx.collection.LruCache


/**
 * A small least-recently-used map from content to what was derived from it (parsed Markdown,
 * highlighted code, a line diff). A LazyColumn row loses its `remember`ed values when it scrolls
 * away or its key changes; this keeps the derived value for the same content across those, and
 * across the transcript and work mappings that ask for it again on every update.
 *
 * Thread-safe; [compute] runs outside the lock, so two threads may both compute a miss once.
 */
class ContentMemo<K : Any, V : Any>(capacity: Int) {
    private val entries = LruCache<K, V>(capacity)

    fun getOrPut(key: K, compute: () -> V): V = entries[key] ?: compute().also { entries.put(key, it) }

    val size: Int get() = entries.size()

    fun clear() = entries.evictAll()
}
