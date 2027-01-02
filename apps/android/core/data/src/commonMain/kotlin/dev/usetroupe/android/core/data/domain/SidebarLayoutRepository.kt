package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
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

    /**
     * The computer has no layout yet, so nothing was written and nothing moved. Only a desktop
     * makes the first one, out of the groups and the order it still holds itself: a layout made
     * here would have none, and the desktop would drop its own for it (`importArrangement`).
     */
    data object NoLayoutYet : PlaceResult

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
    private val kept = MutableStateFlow(SidebarLayout())

    /** The layout with this device's unconfirmed changes on top. */
    val layout: StateFlow<SidebarLayout> = combine(stored, pending, kept) { value, ops, kept ->
        val record = (if (value == null) kept.toRecord() else StoredLayout.record(value)) ?: return@combine SidebarLayout()
        SidebarLayout.read(ops.fold(record) { acc, op -> op.applyTo(acc) })
    }.stateIn(scope, SharingStarted.Eagerly, SidebarLayout())

    /**
     * The computer said it has no layout, so a pin or an archive will most likely come back as
     * [PlaceResult.NoLayoutYet]. The watch says the same of a store it could not read; the call decides.
     */
    val noLayoutYet: StateFlow<Boolean> = stored.map { it is JsonNull }.stateIn(scope, SharingStarted.Eagerly, false)

    /** The computer keeps the layout in a newer form than this app reads, so every pin and archive would fail. */
    val isNewer: StateFlow<Boolean> =
        stored.map { it != null && it !is JsonNull && StoredLayout.record(it) == null }.stateIn(scope, SharingStarted.Eagerly, false)

    /** Shows the pins and the archive this phone kept until the host answers. */
    internal fun seed(layout: SidebarLayout) {
        kept.value = layout
    }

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
        // The watch says "absent" of a store it could not read too, so only a read may say there is no layout.
        var base = stored.value?.takeUnless { it is JsonNull }
            ?: read().let { it.okOrNull()?.value ?: return it.unread() }
        repeat(WRITE_ATTEMPTS) {
            if (base is JsonNull) return PlaceResult.NoLayoutYet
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
            base = read().let { it.okOrNull()?.value ?: return it.unread() }
        }
        DataLog.warn("sidebar layout: gave up after $WRITE_ATTEMPTS lost races")
        return PlaceResult.Failed(CAS_FAILED, "Another device keeps changing this list.")
    }

    /** What the host holds now; `JsonNull` when it has no layout. */
    private suspend fun read(): WsResult<StoreReadReply> {
        val seen = stored.value
        val reply = link.request(WsMethods.StoreRead, StoreReadPayload(SIDEBAR_LAYOUT_STORE_KEY))
        val read = reply.okOrNull()
        if (read == null) {
            DataLog.warn("store_read $SIDEBAR_LAYOUT_STORE_KEY failed: ${reply.failureLabel()}")
            return reply
        }
        // A watch frame that came meanwhile stays: the host may have made the layout after it answered this.
        if (stored.compareAndSet(seen, read.value) || read.value !is JsonNull) return reply
        return WsResult.Ok(read.copy(value = stored.value ?: JsonNull))
    }

    private fun WsResult<StoreReadReply>.unread() = PlaceResult.Failed(errOrNull()?.code?.value, failureText())

    private companion object {
        const val WRITE_ATTEMPTS = 3
        const val CAS_FAILED = "STORE_CAS_FAILED"
        const val FORBIDDEN = "forbidden"
        const val UNSUPPORTED = "LAYOUT_UNSUPPORTED"
    }
}
