package dev.usetroupe.android.core.data.testing

import dev.usetroupe.android.core.data.db.TroupeDb

/**
 * Base class for shared tests that need the platform: on Android it runs them under
 * Robolectric (an Android runtime for `android.util.Log` and Room's framework SQLite), on iOS
 * it is empty.
 */
expect abstract class PlatformTest()

/** A fresh database that lives as long as the test; close it in teardown. */
expect fun inMemoryTroupeDb(): TroupeDb

/** `Collections.synchronizedList` on Android; the list itself on iOS, where these tests are single-threaded. */
expect fun <T> synchronizedList(list: MutableList<T>): MutableList<T>

expect fun <K, V> synchronizedMap(map: MutableMap<K, V>): MutableMap<K, V>

expect fun <T> synchronizedSet(set: MutableSet<T>): MutableSet<T>
