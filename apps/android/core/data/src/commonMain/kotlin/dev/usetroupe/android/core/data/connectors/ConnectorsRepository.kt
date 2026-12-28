package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.errOrNull
import dev.usetroupe.android.core.data.domain.failureLabel
import dev.usetroupe.android.core.data.domain.failureText
import dev.usetroupe.android.core.data.domain.okOrNull
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.CONNECTORS_STORE_KEY
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.coroutines.cancellation.CancellationException
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonNull

/** What this phone knows of the computer's connectors. */
sealed interface ConnectorsState {
    /** Nothing came yet. */
    data object Loading : ConnectorsState

    /** The computer's list is not in a form this app reads. It can be neither shown nor changed here. */
    data object Unreadable : ConnectorsState

    data class Ready(val connectors: List<Connector>) : ConnectorsState
}

/** What came of a change to the list. */
sealed interface ConnectorSave {
    /** The list has the change. [connector] is the entry as it is now, null after a removal. */
    data class Saved(val connector: Connector?) : ConnectorSave

    /** Another device removed the connector. */
    data object Gone : ConnectorSave

    /** Nothing was written: another device changed what the connector starts since the reader saw it. */
    data object Changed : ConnectorSave

    /** The change is not in the list; the list shows what the computer has. */
    data class Failed(val code: String?, val message: String?) : ConnectorSave
}

/** Another thing for a connector to start or call: [to], made out of [from], which is what the reader saw. */
class LaunchEdit(val from: ConnectorLaunch, val to: ConnectorLaunch)

/** A removed connector and its place, to put it back. */
data class RemovedConnector(val connector: Connector, internal val index: Int)

/** What came of [ConnectorsRepository.remove]. */
sealed interface ConnectorRemoval {
    /** Gone from the list. [undo] is null when it had gone before. */
    data class Removed(val undo: RemovedConnector?) : ConnectorRemoval

    data class Failed(val code: String?, val message: String?) : ConnectorRemoval
}

/**
 * The connectors of one computer, the same list on every device, kept live by the `store` watch.
 *
 * A change shows at once and is written over a fresh read with its revision. The whole list is one
 * field to the host: when another device wrote in between, the host keeps that list and still
 * answers ok (`src-tauri/src/web/store/lww.rs`). So every reply is read back, and a change that is
 * not in it is applied again over what the host kept. A change runs in the host's scope, so leaving
 * the screen does not lose it.
 *
 * The watch does not tell everything: a connector the host saves itself, for an agent that asked to
 * install it, comes without a frame. So [refresh] reads the list again.
 */
class ConnectorsRepository(
    private val link: HostLink,
    private val scope: CoroutineScope,
    private val idFactory: () -> String = ::randomUuid,
) {
    private val _state = MutableStateFlow<ConnectorsState>(ConnectorsState.Loading)
    private val writes = Mutex()

    /** The list as the host last sent it, and the changes on their way there, the oldest first. */
    private var host: StoredConnectors? = null
    private val pending = ArrayList<ConnectorChange>()

    /** The list the watch told while an answer was on its way. */
    private var told: StoredConnectors? = null

    /**
     * What the last add was about and the id it got, until the list has it for sure. When the answer
     * got lost the entry may be there, so the same add made again goes by the same id.
     */
    private var unanswered: Pair<Any, String>? = null

    /** What this phone gave each chat, and the agent it was given to. */
    private val given = mutableMapOf<SessionId, Pair<AgentId, List<String>>>()

    val state: StateFlow<ConnectorsState> = _state.asStateFlow()

    private val waits = MutableStateFlow(0)

    /** A chat has waited a while to start for a list nobody knows yet, so its screen says that. */
    val holdsStart: Flow<Boolean> = waits.map { it > 0 }.distinctUntilChanged()

    init {
        scope.launch {
            link.watch(WsWatchName.Store, CONNECTORS_STORE_KEY)
                .catch { failure -> DataLog.warn("connectors watch ended: ${simpleNameOf(failure)}") }
                .collect { update ->
                    if (update is WatchUpdate.Store) {
                        told = StoredConnectors.parse(update.state.value.takeIf { update.state.exists })
                        show(told)
                    }
                }
        }
    }

    /** Turns [id] on or off for every chat that starts from now on. */
    suspend fun setEnabled(id: String, on: Boolean): ConnectorSave = save(id, ConnectorChanges.edit(id) { it.withEnabled(on) })

    /**
     * Adds a connector that is on. [name] is checked by the screen ([nameTaken]); a blank one is
     * refused. After a [ConnectorSave.Failed] the same add can be made again: it stays one entry.
     */
    suspend fun add(name: String, launch: ConnectorLaunch): ConnectorSave {
        val connector = Connector.create(idFor(name.trim() to launch), name.trim(), launch) ?: return INVALID
        return save(connector.id, ConnectorChanges.put(connector))
    }

    /**
     * Changes [id]'s name, what it starts or calls, or both; what is null stays as the computer has it
     * now. So a key that another device changed or removed never comes back with an edit made before.
     */
    suspend fun edit(id: String, name: String? = null, launch: LaunchEdit? = null): ConnectorSave {
        val to = launch?.to
        if (name?.isBlank() == true || (to != null && Connector.create(id, "-", to) == null)) return INVALID
        val saved = save(
            id,
            ConnectorChanges.edit(id) { now ->
                // Already there: the same edit made again after a lost answer.
                if (to != null && now.launch != launch.from && now.launch != to) now else now.edited(name?.trim() ?: now.name, to ?: now.launch)
            },
        )
        return if (to != null && saved is ConnectorSave.Saved && saved.connector?.launch != to) ConnectorSave.Changed else saved
    }

    suspend fun remove(id: String): ConnectorRemoval {
        var undo: RemovedConnector? = null
        val written = write { list ->
            val index = list.indexOfFirst { ConnectorChanges.idOf(it) == id }
            // The last list that still had it is the one to go back to.
            list.getOrNull(index)?.let(Connector::parse)?.let { undo = RemovedConnector(it, index) }
            ConnectorChanges.remove(id)(list)
        }
        return when (written) {
            is Write.Failed -> ConnectorRemoval.Failed(written.code, written.message)
            else -> ConnectorRemoval.Removed(undo)
        }
    }

    /** Puts back what [remove] took out, where it was. */
    suspend fun putBack(removed: RemovedConnector): ConnectorSave =
        save(removed.connector.id, ConnectorChanges.put(removed.connector, removed.index))

    /** Whether another connector than [except] has [name]: a screen warns, since an agent tells them apart by it. */
    fun nameTaken(name: String, except: String? = null): Boolean =
        (state.value as? ConnectorsState.Ready)?.connectors.orEmpty().any { it.id != except && it.name == name.trim() }

    /** Adds what an approved install of [target] gave. Made again after a lost answer it takes the place of the first. */
    internal suspend fun install(target: InstallTarget, entry: (id: String, taken: Set<String>) -> Connector?): ConnectorSave {
        val id = idFor(target)
        return save(id, ConnectorChanges.set(id) { taken -> entry(id, taken) })
    }

    private fun idFor(added: Any): String =
        unanswered?.takeIf { it.first == added }?.second ?: idFactory().also { unanswered = added to it }

    /** Reads the list again, after a change that is on its way. Without an answer the list stays as the watch told it. */
    suspend fun refresh() {
        writes.withLock {
            told = null
            val read = read().okOrNull() ?: return
            val answer = StoredConnectors.parse(read.value) ?: return show(null)
            newest(answer)?.let(::show)
        }
    }

    /**
     * What a chat on an agent with [capabilities] starts with now, from a fresh read. It never
     * fails: without an answer it is the list as it shows, and when there is none either the chat
     * starts without connectors and [LaunchConnectors.listUnread] says so. A list that is known does
     * not hold a start for longer than [KNOWN_LIST_WAIT].
     */
    suspend fun forLaunch(capabilities: AgentCapabilities?): LaunchConnectors {
        if (host == null) firstRead() else withTimeoutOrNull(KNOWN_LIST_WAIT) { refresh() }
        return shown()?.let { selectConnectors(it.connectors, capabilities) } ?: LaunchConnectors.Unread
    }

    private suspend fun firstRead() = coroutineScope {
        val late = launch {
            delay(UNKNOWN_LIST_QUIET)
            waits.update { it + 1 }
            try {
                awaitCancellation()
            } finally {
                waits.update { it - 1 }
            }
        }
        refresh()
        late.cancel()
    }

    /** [chat] started or opened again on [agent] with [launch]. */
    internal fun gave(chat: SessionId, agent: AgentId, launch: LaunchConnectors) {
        given[chat] = agent to launch.ids
    }

    /** The ids [chat] runs with on [agent], when it was this phone that put it there. */
    internal fun givenTo(chat: SessionId, agent: AgentId): List<String>? = given[chat]?.takeIf { it.first == agent }?.second

    private suspend fun save(id: String, change: ConnectorChange): ConnectorSave = when (val written = write(change)) {
        is Write.Landed -> {
            if (unanswered?.second == id) unanswered = null
            ConnectorSave.Saved(written.list.connectors.firstOrNull { it.id == id })
        }
        Write.Gone -> ConnectorSave.Gone
        is Write.Failed -> ConnectorSave.Failed(written.code, written.message)
    }

    private sealed interface Write {
        data class Landed(val list: StoredConnectors) : Write

        data object Gone : Write

        data class Failed(val code: String?, val message: String?) : Write
    }

    /** It shows before its turn comes: another change or a read may take a round trip first. */
    private suspend fun write(change: ConnectorChange): Write {
        val written = scope.async {
            pending += change
            publish()
            try {
                writes.withLock {
                    told = null
                    writeOver(change).also { if (it is Write.Landed) host = newest(it.list) ?: it.list }
                }
            } finally {
                pending -= change
                publish()
            }
        }
        return try {
            written.await()
        } catch (gone: CancellationException) {
            // The computer was removed. The caller goes on, or its spinner would stay.
            currentCoroutineContext().ensureActive()
            Write.Failed(null, gone.message)
        }
    }

    /**
     * What the list is after an answer with [answer]. The watch may have told another one meanwhile,
     * and only a read can say which is newer. Null when none did: the computer went, or it never stops changing.
     */
    private suspend fun newest(answer: StoredConnectors): StoredConnectors? {
        var list = answer
        repeat(ATTEMPTS) {
            val other = told
            if (other == null || other.data == list.data) return list
            told = null
            list = read().okOrNull()?.let { StoredConnectors.parse(it.value) } ?: return null
        }
        return null
    }

    private suspend fun writeOver(change: ConnectorChange): Write {
        val read = read()
        val stored = read.okOrNull() ?: return Write.Failed(read.errOrNull()?.code?.value, read.failureText())
        var list = StoredConnectors.parse(stored.value) ?: return Write.Failed(null, UNREADABLE)
        var revision = stored.revision
        repeat(ATTEMPTS) {
            val next = change(list.data) ?: return Write.Gone.also { host = list }
            // Holds for the first read too: a change another device already made needs no write.
            if (next == list.data) return Write.Landed(list)
            val wanted = list.with(next)
            val reply = link.request(WsMethods.StoreWrite, StoreWritePayload(CONNECTORS_STORE_KEY, wanted.value(), revision))
            val written = reply.okOrNull()
            if (written == null) {
                DataLog.warn("store_write $CONNECTORS_STORE_KEY failed: ${reply.failureLabel()}")
                return Write.Failed(reply.errOrNull()?.code?.value, reply.failureText())
            }
            list = if (written.value == null) wanted else StoredConnectors.parse(written.value) ?: return Write.Failed(null, UNREADABLE)
            revision = written.revision
            if (list.data == next) return Write.Landed(list)
        }
        host = list
        DataLog.warn("store_write $CONNECTORS_STORE_KEY: the list kept changing")
        return Write.Failed(null, "Another device is changing the connectors. Try again.")
    }

    private suspend fun read(): WsResult<StoreReadReply> {
        val read = link.request(WsMethods.StoreRead, StoreReadPayload(CONNECTORS_STORE_KEY))
        if (read.errOrNull()?.code == WsErrorCode.NotFound) return WsResult.Ok(ABSENT)
        if (read.okOrNull() == null) DataLog.warn("store_read $CONNECTORS_STORE_KEY failed: ${read.failureLabel()}")
        return read
    }

    private fun show(list: StoredConnectors?) {
        host = list
        if (list == null) _state.value = ConnectorsState.Unreadable else publish()
    }

    private fun publish() {
        _state.value = ConnectorsState.Ready((shown() ?: return).connectors)
    }

    /** The list with the changes that are on their way: a connector somebody just turned off is off. */
    private fun shown(): StoredConnectors? = host?.let { list -> list.with(pending.fold(list.data) { data, change -> change(data) ?: data }) }

    private companion object {
        val KNOWN_LIST_WAIT = 5.seconds

        /** How long a start waits for a list before it says so. */
        val UNKNOWN_LIST_QUIET = 4.seconds

        /** Each round needs another device to have written within one round trip. */
        const val ATTEMPTS = 5
        const val UNREADABLE = "This app cannot read the connector list of this computer."
        val ABSENT = StoreReadReply(JsonNull, revision = 0)
        val INVALID = ConnectorSave.Failed("VALIDATION_ERROR", "Fill in the name and the command or address.")
    }
}
