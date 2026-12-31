package dev.usetroupe.android.ui

import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.nav.SeenComputer
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** The [SeenComputer] of each computer, by its host id, kept on this phone. */
class SeenComputers(private val store: LastPlaceStore) {
    private val turn = Mutex()
    private var read = false
    private val _all = MutableStateFlow<Map<String, SeenComputer>>(emptyMap())

    /** Empty until something was read or learned. */
    val all: StateFlow<Map<String, SeenComputer>> = _all.asStateFlow()

    suspend fun of(hostId: String): SeenComputer = turn.withLock { load()[hostId] ?: SeenComputer() }

    suspend fun learn(hostId: String, change: (SeenComputer) -> SeenComputer) = turn.withLock {
        val before = load()
        save(before, before + (hostId to change(before[hostId] ?: SeenComputer())))
    }

    /** Forgets the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Set<String>) = turn.withLock {
        val before = load()
        save(before, before.filterKeys { it in hostIds })
    }

    private suspend fun load(): Map<String, SeenComputer> {
        if (!read) {
            _all.value = store.seenComputers()
            read = true
        }
        return _all.value
    }

    private suspend fun save(before: Map<String, SeenComputer>, next: Map<String, SeenComputer>) {
        if (next == before) return
        _all.value = next
        store.saveSeenComputers(next)
    }
}
