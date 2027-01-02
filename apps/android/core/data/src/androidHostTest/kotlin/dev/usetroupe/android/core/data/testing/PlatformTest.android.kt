package dev.usetroupe.android.core.data.testing

import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory
import java.util.Collections
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** JUnit's `@RunWith` is inherited, so every subclass runs under Robolectric. */
@RunWith(RobolectricTestRunner::class)
actual abstract class PlatformTest actual constructor()

actual fun inMemoryTroupeDb(): TroupeDb = TroupeDb.inMemory(RuntimeEnvironment.getApplication())

actual fun <T> synchronizedList(list: MutableList<T>): MutableList<T> = Collections.synchronizedList(list)

actual fun <K, V> synchronizedMap(map: MutableMap<K, V>): MutableMap<K, V> = Collections.synchronizedMap(map)

actual fun <T> synchronizedSet(set: MutableSet<T>): MutableSet<T> = Collections.synchronizedSet(set)
