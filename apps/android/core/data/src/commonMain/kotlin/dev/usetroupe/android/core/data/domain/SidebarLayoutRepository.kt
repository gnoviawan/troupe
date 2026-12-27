package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull

/** The store key of the layout every device of a computer shares (`sidebar_sync.rs` `KEY`). */
const val SIDEBAR_LAYOUT_STORE_KEY: String = "shared/cas/sidebar/layout"

/** What became of a pin or an archive. */
sealed interface PlaceResult {
    /** The computer has it, or had it already. */
    data object Saved : PlaceResult

    /** This device may only look. */
    data object NotAllowed : PlaceResult

    /** Not saved, and the list shows the old place again. [code] is null when no answer came. */
    data class Failed(val code: String?, val message: String?) : PlaceResult
}

/**
 * The shared layout, kept live by the `store` watch. A change shows at once and is written over
 * exactly the value it was made on; when another device wrote first, the record is read again and
 * the change applied to that (`sidebar-layout-sync.ts` `commit`).
 */
class SidebarLayoutRepository(
    private val link: HostLink,
    scope: CoroutineScope,
    private val idFactory: () -> String = ::randomUuid,
) {
    /** The stored value as the host last gave it; `JsonNull` when it has none, null before the first answer. */
    private val stored = MutableStateFlow<JsonElement?>(null)

    /** Changes shown but not confirmed, oldest first. */
    private val pending = MutableStateFlow<List<SidebarOp>>(emptyList())
    private val writes = Mutex()

    /** The layout with this device's unconfirmed changes on top. */
    val layout: StateFlow<SidebarLayout> = combine(stored, pending) { value, ops ->
        val record = StoredLayout.record(value ?: JsonNull) ?: return@combine SidebarLayout()
        SidebarLayout.read(ops.fold(record) { acc, op -> op.applyTo(acc) })
    }.stateIn(scope, SharingStarted.Eagerly, SidebarLayout())

    init {
        scope.launch {
            link.watch(WsWatchName.Store, SIDEBAR_LAYOUT_STORE_KEY)
                .catch { failure -> DataLog.warn("sidebar layout watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    if (update is WatchUpdate.Store) stored.value = update.state.value?.takeIf { update.state.exists } ?: JsonNull
                }
        }
    }

    internal suspend fun apply(op: SidebarOp): PlaceResult {
        pending.update { it + op }
        try {
            return writes.withLock { write(op) }
        } finally {
            pending.update { it - op }
        }
    }

    private suspend fun write(op: SidebarOp): PlaceResult {
        var base = stored.value ?: read() ?: return UNREADABLE
        repeat(WRITE_ATTEMPTS) {
            val record = StoredLayout.record(base)
                ?: return PlaceResult.Failed(UNSUPPORTED, "The computer keeps this list in a newer form than this app reads.")
            val next = op.applyTo(record)
            if (next === record) return PlaceResult.Saved
            val value = StoredLayout.wrap(base, next)
            val seen = stored.value
            val reply = link.request(
                WsMethods.StoreWrite,
                StoreWritePayload(SIDEBAR_LAYOUT_STORE_KEY, value, expected = base, commandId = idFactory()),
            )
            val written = reply.okOrNull()
            if (written != null) {
                // A watch frame that came meanwhile is this write's echo or something newer.
                stored.compareAndSet(seen, written.value ?: value)
                return PlaceResult.Saved
            }
            val code = reply.errOrNull()?.code?.value
            if (code != CAS_FAILED) {
                DataLog.warn("store_write $SIDEBAR_LAYOUT_STORE_KEY failed: ${reply.failureLabel()}")
                return if (code == FORBIDDEN) PlaceResult.NotAllowed else PlaceResult.Failed(code, reply.failureText())
            }
            base = read() ?: return UNREADABLE
        }
        DataLog.warn("sidebar layout: gave up after $WRITE_ATTEMPTS lost races")
        return PlaceResult.Failed(CAS_FAILED, "Another device keeps changing this list.")
    }

    /** What the host holds now, or null when it did not say. */
    private suspend fun read(): JsonElement? {
        val reply = link.request(WsMethods.StoreRead, StoreReadPayload(SIDEBAR_LAYOUT_STORE_KEY))
        val value = reply.okOrNull()?.value
        if (value == null) DataLog.warn("store_read $SIDEBAR_LAYOUT_STORE_KEY failed: ${reply.failureLabel()}")
        return value?.also { stored.value = it }
    }

    private companion object {
        const val WRITE_ATTEMPTS = 3
        const val CAS_FAILED = "STORE_CAS_FAILED"
        const val FORBIDDEN = "forbidden"
        const val UNSUPPORTED = "LAYOUT_UNSUPPORTED"
        val UNREADABLE = PlaceResult.Failed(null, "The computer did not answer.")
    }
}
