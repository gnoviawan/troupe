package dev.usetroupe.android.core.data.testing

import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory

actual abstract class PlatformTest actual constructor()

actual fun inMemoryTroupeDb(): TroupeDb = TroupeDb.inMemory()

actual fun <T> synchronizedList(list: MutableList<T>): MutableList<T> = list

actual fun <K, V> synchronizedMap(map: MutableMap<K, V>): MutableMap<K, V> = map

actual fun <T> synchronizedSet(set: MutableSet<T>): MutableSet<T> = set
