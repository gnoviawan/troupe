package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.connectors.ChatConnectorList
import dev.usetroupe.android.core.data.connectors.ConnectorAnswer
import dev.usetroupe.android.core.data.connectors.ConnectorIcon
import dev.usetroupe.android.core.data.connectors.ConnectorSave
import dev.usetroupe.android.core.data.connectors.ConnectorSignIn
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.RestartBlock
import dev.usetroupe.android.core.data.connectors.RestartCheck
import dev.usetroupe.android.core.data.connectors.RestartResult
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.session.ComposerConnectors
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.emitAll

/** A computer with [connectors], each a server on the web. */
class FakeConnectors(vararg connectors: Connector) : ComposerConnectors {
    override val list = MutableStateFlow<ConnectorsState>(ConnectorsState.Ready(connectors.toList()))
    override val statuses = MutableStateFlow<Map<String, ConnectorStatus>>(emptyMap())
    override val logos = MutableStateFlow<Map<String, ConnectorIcon>>(emptyMap())
    override val tells = MutableStateFlow<Boolean?>(true)
    override val restarting = MutableStateFlow<Set<SessionId>>(emptySet())
    override val holdsStart = MutableStateFlow(false)
    val capabilities = MutableStateFlow<AgentCapabilities?>(null)
    val chatList = MutableStateFlow(ChatConnectorList.Current)

    /** The lists tried, by names, and how often a chat was compared. */
    val looks = mutableListOf<List<String>>()
    val logoReads = mutableListOf<List<String>>()
    val again = mutableListOf<String>()
    var compared = 0

    /** Set to have the computer not save a switch. */
    var refusal: ConnectorSave? = null

    /** Set to have the computer answer only when it completes. */
    var hold: CompletableDeferred<Unit>? = null
    var check: RestartCheck = RestartCheck.Ready(stopsBackgroundWork = false)
    var restartResult: RestartResult = RestartResult.Restarted(AgentId("agent-2"), LaunchConnectors.None)
    val restarts = mutableListOf<String>()

    /** What each of [restarts] may stop. */
    val mayStop = mutableListOf<Boolean>()

    var signInStart: ConnectorAnswer<ConnectorSignIn> = ConnectorAnswer.Ok(ConnectorSignIn("https://sign.in/authorize?state=s-1&x=1", "http://127.0.0.1:41999/oauth/callback"))
    val finishes = ArrayDeque<ConnectorAnswer<Unit>>()
    val finished = mutableListOf<String>()
    var holdsSignIn = false

    /** Set to have the computer trade a sign-in only when it completes. */
    var tradeHold: CompletableDeferred<Unit>? = null

    override fun capabilities(chatId: SessionId?, configId: String?): Flow<AgentCapabilities?> = capabilities

    override suspend fun setEnabled(id: String, on: Boolean): ConnectorSave {
        hold?.await()
        refusal?.let { return it }
        val changed = (list.value as ConnectorsState.Ready).connectors.map { if (it.id == id) it.withEnabled(on) else it }
        list.value = ConnectorsState.Ready(changed)
        return ConnectorSave.Saved(changed.first { it.id == id })
    }

    override suspend fun loadLogos(connectors: List<Connector>, dark: Boolean) {
        logoReads += connectors.map { it.name }
    }

    override fun look(connectors: List<Connector>, dark: Boolean) {
        looks += connectors.map { it.name }
    }

    override fun tryAgain(connector: Connector) {
        again += connector.name
    }

    override fun listOf(chatId: SessionId): Flow<ChatConnectorList> = flow {
        compared++
        emitAll(chatList)
    }

    override fun check(chat: ChatSummary, gate: SwitchGateInputs): RestartCheck = when {
        gate.moving -> RestartCheck.Blocked(RestartBlock.Moving)
        gate.switching -> RestartCheck.Blocked(RestartBlock.Switching)
        else -> check
    }

    override suspend fun restart(chat: ChatSummary, gate: SwitchGateInputs, mayStopWork: Boolean): RestartResult {
        restarts += chat.id.value
        mayStop += mayStopWork
        hold?.await()
        return restartResult
    }

    override suspend fun startSignIn(url: String): ConnectorAnswer<ConnectorSignIn> {
        hold?.await()
        return signInStart
    }

    override suspend fun finishSignIn(callbackUrl: String): ConnectorAnswer<Unit> {
        finished += callbackUrl
        tradeHold?.await()
        return finishes.removeFirstOrNull() ?: ConnectorAnswer.Ok(Unit)
    }

    override suspend fun signedIn(url: String, started: ConnectorSignIn): ConnectorAnswer<Boolean> = ConnectorAnswer.Ok(holdsSignIn)

    companion object {
        fun connector(name: String, on: Boolean = true): Connector =
            checkNotNull(Connector.create("id-${name.lowercase()}", name, ConnectorLaunch.Remote("https://${name.lowercase()}.example/mcp"))).withEnabled(on)
    }
}
