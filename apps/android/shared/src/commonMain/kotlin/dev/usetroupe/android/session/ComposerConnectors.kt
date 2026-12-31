package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.connectors.ChatConnectorList
import dev.usetroupe.android.core.data.connectors.ConnectorAnswer
import dev.usetroupe.android.core.data.connectors.ConnectorIcon
import dev.usetroupe.android.core.data.connectors.ConnectorSave
import dev.usetroupe.android.core.data.connectors.ConnectorSignIn
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.connectors.RestartCheck
import dev.usetroupe.android.core.data.connectors.RestartResult
import dev.usetroupe.android.core.data.domain.AgentsRepository
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map

/** What the composer asks of the connectors of one computer: [HostConnectors] behind a seam for its tests. */
interface ComposerConnectors {
    val list: StateFlow<ConnectorsState>
    val statuses: StateFlow<Map<String, ConnectorStatus>>
    val logos: StateFlow<Map<String, ConnectorIcon>>

    /** Whether the computer tells this phone [statuses]; null until it was asked. */
    val tells: StateFlow<Boolean?>
    val restarting: StateFlow<Set<SessionId>>

    /** A chat has waited a while to start because the computer did not send [list] yet. */
    val holdsStart: Flow<Boolean> get() = flowOf(false)

    /** What the agent of [chatId] can do, or a running one of [configId] before there is a chat; null while none runs. */
    fun capabilities(chatId: SessionId?, configId: String?): Flow<AgentCapabilities?>

    suspend fun setEnabled(id: String, on: Boolean): ConnectorSave

    suspend fun loadLogos(connectors: List<Connector>, dark: Boolean)

    /** Logos, and a try of each one that is on. */
    fun look(connectors: List<Connector>, dark: Boolean)

    fun tryAgain(connector: Connector)

    /** Which list [chatId] runs with. It asks the computer after every change, so collect it only while it shows. */
    fun listOf(chatId: SessionId): Flow<ChatConnectorList>

    fun check(chat: ChatSummary, gate: SwitchGateInputs): RestartCheck

    suspend fun restart(chat: ChatSummary, gate: SwitchGateInputs, mayStopWork: Boolean): RestartResult

    suspend fun startSignIn(url: String): ConnectorAnswer<ConnectorSignIn>

    suspend fun finishSignIn(callbackUrl: String): ConnectorAnswer<Unit>

    /** Whether [started] ended in a sign-in. */
    suspend fun signedIn(url: String, started: ConnectorSignIn): ConnectorAnswer<Boolean>
}

internal class HostComposerConnectors(private val host: HostConnectors, private val agents: AgentsRepository) : ComposerConnectors {
    override val list get() = host.list.state
    override val statuses get() = host.health.statuses
    override val logos get() = host.health.logos
    override val tells get() = host.health.tells
    override val restarting get() = host.chats.restarting
    override val holdsStart get() = host.list.holdsStart

    override fun capabilities(chatId: SessionId?, configId: String?): Flow<AgentCapabilities?> = agents.agents.map { running ->
        running.firstOrNull { agent -> if (chatId != null) agent.owns(chatId) else agent.configId == configId }?.capabilities
    }.distinctUntilChanged()

    override suspend fun setEnabled(id: String, on: Boolean) = host.list.setEnabled(id, on)
    override suspend fun loadLogos(connectors: List<Connector>, dark: Boolean) {
        host.health.loadLogos(connectors, dark)
    }
    override fun look(connectors: List<Connector>, dark: Boolean) = host.health.look(connectors, dark)
    override fun tryAgain(connector: Connector) = host.health.again(connector)
    override fun listOf(chatId: SessionId) = host.chats.follow(chatId)
    override fun check(chat: ChatSummary, gate: SwitchGateInputs) = host.chats.check(chat, gate)
    override suspend fun restart(chat: ChatSummary, gate: SwitchGateInputs, mayStopWork: Boolean) = host.chats.restart(chat, gate, mayStopWork)
    override suspend fun startSignIn(url: String) = host.services.startSignIn(url)
    override suspend fun finishSignIn(callbackUrl: String) = host.services.finishSignIn(callbackUrl)
    override suspend fun signedIn(url: String, started: ConnectorSignIn) = host.services.signedIn(url, started)
}
