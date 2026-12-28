package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.model.Connector
import kotlin.time.Duration.Companion.minutes
import kotlin.time.TimeMark
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

/** How a connector does, as the computer found it when it tried it. */
sealed interface ConnectorStatus {
    data object Checking : ConnectorStatus

    data class Works(val tools: List<ConnectorTool>) : ConnectorStatus

    data object SignInNeeded : ConnectorStatus

    data object Unreachable : ConnectorStatus
}

/**
 * How the connectors of one computer do, by id, and their logos. The computer tries them only when
 * a screen asks ([look]), since a try starts the connector. It says nothing about one that was not
 * tried, and [statuses] stays empty on a computer that does not serve this to this phone.
 */
class ConnectorHealth(
    private val services: ConnectorServices,
    private val catalog: ConnectorCatalog,
    private val scope: CoroutineScope,
    private val time: TimeSource = TimeSource.Monotonic,
) {
    /** What a try was about; an edited connector needs a new one. */
    private data class Tried(val connector: Connector, val at: TimeMark)

    private val _statuses = MutableStateFlow<Map<String, ConnectorStatus>>(emptyMap())
    val statuses: StateFlow<Map<String, ConnectorStatus>> = _statuses.asStateFlow()

    private val _logos = MutableStateFlow<Map<String, ConnectorIcon>>(emptyMap())

    /** The logos by connector id. One without a logo is not in it. */
    val logos: StateFlow<Map<String, ConnectorIcon>> = _logos.asStateFlow()

    private val _tells = MutableStateFlow<Boolean?>(null)

    /** Whether the computer serves status and logos to this phone; null until it was asked. */
    val tells: StateFlow<Boolean?> = _tells.asStateFlow()

    private val tried = mutableMapOf<String, Tried>()
    private val atOnce = Semaphore(AT_ONCE)
    private var logosFor: Pair<Set<String>, Boolean>? = null

    /**
     * Reads the logos of [connectors] and tries the ones that are on. One tried in the last minutes
     * keeps its answer. Call it when a screen shows them.
     */
    fun look(connectors: List<Connector>, dark: Boolean) {
        scope.launch {
            // The logo route is quick and shares its fate with the others: a computer that refuses
            // it is not asked for more, and no row says "Checking" for nothing.
            if (loadLogos(connectors, dark)) connectors.filter { it.enabled }.forEach { tryOnce(it, again = false) }
        }
    }

    /** Tries [connector] again now. */
    fun again(connector: Connector) = tryOnce(connector, again = true)

    /**
     * Reads the logos of [connectors]. False when the computer does not serve the connector routes to
     * this phone. That is asked again every time: the phone can be allowed, or the computer updated.
     */
    suspend fun loadLogos(connectors: List<Connector>, dark: Boolean): Boolean {
        val wanted = connectors.mapTo(mutableSetOf()) { it.id } to dark
        if (connectors.isEmpty() || (served && wanted == logosFor)) return served
        return readLogos(connectors, dark, wanted).also { _tells.value = it }
    }

    private suspend fun readLogos(connectors: List<Connector>, dark: Boolean, wanted: Pair<Set<String>, Boolean>): Boolean {
        when (val answer = services.icons(connectors, dark)) {
            is ConnectorAnswer.Ok -> {
                served = true
                logosFor = wanted
                _logos.value = answer.value
            }
            is ConnectorAnswer.Failed -> {
                served = answer.code !in REFUSED
                if (served) logosFor = null else fromCatalog(connectors, wanted)
            }
            ConnectorAnswer.NotOffered -> {
                served = false
                fromCatalog(connectors, wanted)
            }
        }
        return served
    }

    private var served = false

    /** The catalog's icons come over a request that older computers serve too. */
    private suspend fun fromCatalog(connectors: List<Connector>, wanted: Pair<Set<String>, Boolean>) {
        if (wanted == logosFor) return
        val found = connectors.mapNotNull { connector ->
            val icon = connector.origin?.let { catalog.icon(it.name) } ?: return@mapNotNull null
            connector.id to ConnectorIcon("data:${icon.contentType};base64,${icon.base64}", "catalog")
        }
        logosFor = wanted
        _logos.value = found.toMap()
    }

    private fun tryOnce(connector: Connector, again: Boolean) {
        val id = connector.id
        val last = tried[id]
        val known = last != null && last.connector.launch == connector.launch && last.at.elapsedNow() < FRESH && _statuses.value[id] != null
        if (known && !again) return
        val mine = Tried(connector, time.markNow())
        tried[id] = mine
        _statuses.update { it + (id to ConnectorStatus.Checking) }
        scope.launch {
            val status = atOnce.withPermit { services.check(connector) }.status()
            // A newer try of the same connector has the word.
            if (tried[id] !== mine) return@launch
            _statuses.update { if (status == null) it - id else it + (id to status) }
        }
    }

    /** Null when nobody tried the connector: the phone lost the computer, or it does not serve this. */
    private fun ConnectorAnswer<ConnectorCheck>.status(): ConnectorStatus? = when (this) {
        is ConnectorAnswer.Ok -> when (val check = value) {
            is ConnectorCheck.Connected -> ConnectorStatus.Works(check.tools)
            ConnectorCheck.SignInNeeded -> ConnectorStatus.SignInNeeded
            is ConnectorCheck.NotConnected -> ConnectorStatus.Unreachable
        }
        is ConnectorAnswer.Failed -> if (code in REFUSED || code == WorkspaceCodes.UNREACHABLE) null else ConnectorStatus.Unreachable
        ConnectorAnswer.NotOffered -> null
    }

    private companion object {
        /** A try can start a program on the computer. */
        const val AT_ONCE = 4
        val FRESH = 5.minutes

        /** A phone that can only watch gets no status and no logos (`capabilities.rs`). */
        val REFUSED = setOf(WorkspaceCodes.READ_ONLY, WorkspaceCodes.FORBIDDEN)
    }
}
