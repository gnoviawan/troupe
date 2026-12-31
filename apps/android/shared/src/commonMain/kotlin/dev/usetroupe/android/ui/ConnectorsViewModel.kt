package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.connectors.ChatConnectorList
import dev.usetroupe.android.core.data.connectors.ConnectorAnswer
import dev.usetroupe.android.core.data.connectors.ConnectorIcon
import dev.usetroupe.android.core.data.connectors.ConnectorSave
import dev.usetroupe.android.core.data.connectors.ConnectorSignIn
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.LaunchConnectors
import dev.usetroupe.android.core.data.connectors.RestartCheck
import dev.usetroupe.android.core.data.connectors.RestartResult
import dev.usetroupe.android.core.data.connectors.reaches
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.SwitchGateInputs
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.chat.connectors.ChatConnectorsUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.chat.connectors.ConnectorListUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorRowUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorStatusUi
import dev.usetroupe.android.feature.chat.connectors.ConnectorsUiState
import dev.usetroupe.android.feature.chat.connectors.RestartUi
import dev.usetroupe.android.session.ComposerConnectors
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onCompletion
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withTimeoutOrNull
import okio.IOException

/** A sign-in on its way: the computer makes the page, then it is [inBrowser]. */
internal data class SignInNow(
    val hostId: String,
    val connectorId: String,
    val inBrowser: Boolean = false,
    /** The browser is done and the computer trades what it brought back. That works once, so nothing may start over now. */
    val finishing: Boolean = false,
)

/** Which composer the connectors are for. */
internal data class ConnectorPlace(
    val workspace: HostWorkspace?,
    /** The open chat; null before it starts. */
    val chatId: String? = null,
    /** The agent of the chat, or the one that is picked for it. */
    val configId: String? = null,
    val agentName: String = "Agent",
    /** Their page is on the screen: only then is the computer asked how each one does. */
    val open: Boolean = false,
)

/**
 * The computer's connectors in every composer. The switch is one for all of its chats, a sign-in
 * goes on when the sheet closes, and what a chat started without is said once, so one model serves
 * them all.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorsViewModel(
    private val sessions: SessionPort,
    private val callback: SignInCallback,
) : ViewModel() {
    private val _dark = MutableStateFlow(false)
    internal val dark: StateFlow<Boolean> = _dark.asStateFlow()

    private val _signIn = MutableStateFlow<SignInNow?>(null)

    /** The sign-in that is on its way. */
    internal val signIn: StateFlow<SignInNow?> = _signIn.asStateFlow()

    /** Addresses put in by hand for that sign-in. */
    private val pasted = Channel<String>(capacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    private var signingIn: Job? = null

    /** The computers whose connectors page is on the screen, once for each composer that shows it. */
    private val pagesOf = ArrayList<String>()

    /** The pages of Settings among them: there a sign-in can end with an address that is pasted. */
    private val settingsOf = ArrayList<String>()

    /** What each chat ran with when somebody last looked: its page opens on that and not on nothing. */
    private val seen = HashMap<String, ChatConnectorList>()

    /** What was said about the agents of a computer that cannot use a connector. */
    private val told = HashSet<Triple<String, String, Set<String>>>()

    private val _toast = MutableStateFlow<ToastMessage?>(null)
    val toast: StateFlow<ToastMessage?> = _toast.asStateFlow()

    private val _signInPages = Channel<String>(capacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** Sign-in pages to open in the browser. */
    val signInPages: Flow<String> = _signInPages.receiveAsFlow()

    private val _pages = Channel<ConnectorEvent>(capacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The composer asks for a page in Settings: [ConnectorEvent.Manage] or [ConnectorEvent.Add]. */
    internal val pages: Flow<ConnectorEvent> = _pages.receiveAsFlow()

    private val _signedIn = Channel<Unit>(capacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The browser is done, or nobody hears it any more: the app can come back in front of it. */
    val signedIn: Flow<Unit> = _signedIn.receiveAsFlow()

    init {
        // A note is about the computer it was said on.
        viewModelScope.launch { sessions.workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect { toastGone() } }
    }

    fun toastGone() {
        _toast.value = null
        val ended = action ?: return
        viewModelScope.launch {
            delay(ACTION_FOLLOWS)
            if (action === ended) action = null
        }
    }

    /**
     * What the toast's action does. It outlives the toast by a moment, because a tap ends the toast before its
     * action comes. No longer: the Undo of a removed connector has its keys.
     */
    private var action: (() -> Unit)? = null

    fun toastAction() {
        action?.invoke()
        action = null
    }

    /** Holds [hostId]'s connector pages in Settings as shown until it is cancelled. */
    internal suspend fun shownInSettings(hostId: String): Nothing {
        pagesOf += hostId
        settingsOf += hostId
        try {
            awaitCancellation()
        } finally {
            pagesOf -= hostId
            settingsOf -= hostId
        }
    }

    /** The address the browser ended at, for a sign-in this phone did not hear come back. */
    internal fun paste(address: String) {
        pasted.trySend(address)
    }

    /** The logos are drawn for one theme. */
    fun follow(dark: Boolean) {
        _dark.value = dark
    }

    internal fun at(places: Flow<ConnectorPlace>): Flow<ConnectorsUiState?> = places.distinctUntilChanged().flatMapLatest { place ->
        val host = place.workspace
        val connectors = host?.composerConnectors ?: return@flatMapLatest flowOf(null)
        // Again when the computer comes back or lets this phone make changes: it may tell more then.
        val access = sessions.links.map { (it[host.hostId] as? LinkState.Connected)?.write }.distinctUntilChanged()
        val list = combine(connectors.list, dark, access, ::Triple).distinctUntilChanged().onEach { (state, dark, access) ->
            val all = (state as? ConnectorsState.Ready)?.connectors.orEmpty()
            if (all.isEmpty() || access == null) return@onEach
            if (place.open) connectors.look(all, dark) else viewModelScope.launch { connectors.loadLogos(all, dark) }
        }
        val known = combine(connectors.statuses, connectors.logos, connectors.tells, connectors.capabilities(place.chatId?.let(::SessionId), place.configId), signIn) { statuses, logos, tells, capabilities, signIn ->
            Known(statuses, logos, notAsked = tells == null, capabilities, signIn?.takeIf { it.hostId == host.hostId })
        }
        val shown = combine(list, known, chatOf(connectors, place), watching(host)) { (state, _, access), facts, chat, viewOnly ->
            ConnectorsUiState(state.shown(facts, place.agentName, asking = place.open && access != null && facts.notAsked), chat, viewOnly)
        }
        if (place.open) shown.onStart { pagesOf += host.hostId }.onCompletion { pagesOf -= host.hostId } else shown
    }

    private data class Known(
        val statuses: Map<String, ConnectorStatus>,
        val logos: Map<String, ConnectorIcon>,
        val notAsked: Boolean,
        val capabilities: AgentCapabilities?,
        val signIn: SignInNow?,
    )

    /** With [asking] each row says from the start that it is checked, so its name does not make room for that later. */
    private fun ConnectorsState.shown(known: Known, agentName: String, asking: Boolean): ConnectorListUi = when (this) {
        ConnectorsState.Loading -> ConnectorListUi.Loading
        ConnectorsState.Unreadable -> ConnectorListUi.Unreadable
        is ConnectorsState.Ready -> ConnectorListUi.Ready(
            connectors.map { connector ->
                val canUse = known.capabilities.reaches(connector)
                ConnectorRowUi(
                    id = connector.id,
                    name = connector.name,
                    on = connector.enabled,
                    logo = known.logos[connector.id]?.dataUri,
                    status = (known.statuses[connector.id] ?: ConnectorStatus.Checking.takeIf { asking })?.takeIf { connector.enabled && canUse }?.shown(connector, known.signIn?.takeIf { it.connectorId == connector.id }),
                    unsupportedBy = agentName.takeUnless { canUse },
                )
            }.placed(known.statuses),
        )
    }

    /** The order the rows have, and the answers it was made of. */
    private var order: List<String> = emptyList()
    private var orderedBy: Map<String, ConnectorStatus>? = null

    /** Broken ones first. The order changes only with new answers, so no row moves away under the finger that switches it. */
    private fun List<ConnectorRowUi>.placed(answers: Map<String, ConnectorStatus>): List<ConnectorRowUi> {
        val rows = if (answers !== orderedBy && ConnectorStatus.Checking !in answers.values) {
            orderedBy = answers
            sortedByDescending { it.status?.broken == true }
        } else {
            sortedBy { row -> order.indexOf(row.id).let { if (it < 0) size else it } }
        }
        order = rows.map { it.id }
        return rows
    }

    private fun ConnectorStatus.shown(connector: Connector, now: SignInNow?): ConnectorStatusUi = when (this) {
        ConnectorStatus.Checking -> ConnectorStatusUi.Checking
        is ConnectorStatus.Works -> ConnectorStatusUi.Works(tools.size)
        ConnectorStatus.SignInNeeded -> ConnectorStatusUi.NeedsSignIn(
            opening = now != null && !now.inBrowser && !now.finishing,
            canSignIn = connector.launch is ConnectorLaunch.Remote,
            finishing = now?.finishing == true,
        )
        ConnectorStatus.Unreachable -> ConnectorStatusUi.Unreachable
    }

    private fun chatOf(connectors: ComposerConnectors, place: ConnectorPlace): Flow<ChatConnectorsUi?> {
        val id = place.chatId ?: return flowOf(null)
        val asked = if (place.open) connectors.listOf(SessionId(id)).onEach { seen[id] = it } else emptyFlow()
        return combine(asked.onStart { emit(seen[id] ?: ChatConnectorList.Unknown) }, connectors.restarting) { list, restarting ->
            when {
                SessionId(id) in restarting -> ChatConnectorsUi.Previous(RestartUi.Restarting)
                list == ChatConnectorList.Current -> ChatConnectorsUi.Current
                list == ChatConnectorList.Previous -> ChatConnectorsUi.Previous()
                else -> null
            }
        }
    }

    private fun watching(host: HostWorkspace) = combine(sessions.links, sessions.deviceChanges) { links, changes ->
        val link = links[host.hostId] as? LinkState.Connected
        if (link?.write == false) ChatMapping.viewOnly(changes[host.hostId], THE_COMPUTER) else null
    }.distinctUntilChanged()

    internal fun onEvent(event: ConnectorEvent) {
        val host = sessions.workspace.value ?: return
        val connectors = host.composerConnectors ?: return
        fun connector(id: String) = (connectors.list.value as? ConnectorsState.Ready)?.connectors?.firstOrNull { it.id == id }
        when (event) {
            is ConnectorEvent.Switch -> connector(event.id)?.let { switch(host, connectors, it, event.on) }
            is ConnectorEvent.TryAgain -> connector(event.id)?.let(connectors::tryAgain)
            is ConnectorEvent.SignIn -> connector(event.id)?.let { signIn(host, connectors, it) }
            ConnectorEvent.AskForAccess -> sessions.askToMakeChanges(host.hostId)
            ConnectorEvent.Manage, ConnectorEvent.Add -> _pages.trySend(event)
            // Only the model of the chat knows what the chat is doing.
            is ConnectorEvent.RestartChat, ConnectorEvent.KeepChat -> Unit
        }
    }

    private fun switch(host: HostWorkspace, connectors: ComposerConnectors, connector: Connector, on: Boolean) {
        viewModelScope.launch {
            when (connectors.setEnabled(connector.id, on)) {
                is ConnectorSave.Saved -> Unit
                ConnectorSave.Gone, ConnectorSave.Changed -> say(host, "${connector.name} was removed on another device.")
                is ConnectorSave.Failed -> say(host, "Couldn't save. ${connector.name} is still ${if (on) "off" else "on"}.", error = true)
            }
        }
    }

    /**
     * Signs in to [connector] in the browser. The address the browser ends at is this phone's own,
     * where [callback] hears it, and the computer trades it for the sign-in. A second tap starts over.
     */
    private fun signIn(host: HostWorkspace, connectors: ComposerConnectors, connector: Connector) {
        val url = (connector.launch as? ConnectorLaunch.Remote)?.url ?: return
        val ending = _signIn.value?.takeIf { it.finishing }
        if (ending?.hostId == host.hostId && ending.connectorId == connector.id) return
        val before = signingIn
        val fromPage = host.hostId in pagesOf
        signingIn = viewModelScope.launch {
            // It may listen where this one is about to.
            if (ending == null) before?.cancelAndJoin() else before?.join()
            val now = SignInNow(host.hostId, connector.id)
            _signIn.value = now
            val begun = try {
                connectors.startSignIn(url)
            } finally {
                _signIn.value = null
            }
            // The person went on to something else before there was a page to open.
            if (!shows(host) || (fromPage && host.hostId !in pagesOf)) return@launch
            val page = when (begun) {
                is ConnectorAnswer.Ok -> begun.value
                is ConnectorAnswer.Failed -> return@launch say(host, "Couldn't start the sign-in to ${connector.name}. Try again.", error = true)
                ConnectorAnswer.NotOffered -> return@launch say(host, "Sign in to ${connector.name} on the computer.")
            }
            // The connector's own server names this address, so it may only be a page on the web.
            val state = page.authUrl.takeIf { it.startsWith("https://", ignoreCase = true) || it.startsWith("http://", ignoreCase = true) }
                ?.let { queryOf(it.substringAfter('?', "").substringBefore('#'), "state") }
            var opened = false
            val open = {
                opened = true
                _signIn.value = now.copy(inBrowser = true)
                _signInPages.trySend(page.authUrl)
                Unit
            }
            val address = try {
                state?.let { comesBack(host, page, it, open) }
            } catch (_: IOException) {
                // The page over the app leads nowhere now.
                _signedIn.trySend(Unit)
                return@launch say(host, "The sign-in to ${connector.name} did not finish. Try again.", error = true)
            } finally {
                _signIn.value = null
            }
            if (!opened) return@launch say(host, "Couldn't start the sign-in to ${connector.name}. Try again.", error = true)
            // Closed or forgotten in the browser: the row still offers Sign in.
            if (address == null) return@launch
            _signIn.value = now.copy(finishing = true)
            try {
                if (finish(host, connectors, url, page, address)) {
                    connectors.tryAgain(connector)
                } else {
                    say(host, "The sign-in to ${connector.name} did not finish. Try again.", error = true)
                }
            } finally {
                _signIn.value = null
            }
        }
    }

    /** The address the browser came to: this phone hears it, or somebody pastes it. Null when neither came. */
    private suspend fun comesBack(host: HostWorkspace, page: ConnectorSignIn, state: String, open: () -> Unit): String? = coroutineScope {
        while (pasted.tryReceive().isSuccess) Unit
        val byHand = async {
            var address = pasted.receive().trim()
            while (!address.endsSignIn(page, state)) {
                say(host, "That is not where this sign-in ended. Copy the whole address of the page.", error = true)
                address = pasted.receive().trim()
            }
            address
        }
        val heard = async {
            var opened = false
            val address = callback.receive(page.redirectUri, state) {
                opened = true
                open()
            }
            when {
                address != null -> address.also { _signedIn.trySend(Unit) }
                // Another app holds the port. The page still works, and its address can be pasted.
                !opened && host.hostId in settingsOf -> {
                    open()
                    withTimeoutOrNull(SIGN_IN_LIFE) { byHand.await() }
                }
                else -> null
            }
        }
        try {
            select {
                heard.onAwait { it }
                byHand.onAwait { it }
            }
        } finally {
            heard.cancel()
            byHand.cancel()
        }
    }

    private fun String.endsSignIn(page: ConnectorSignIn, state: String): Boolean =
        substringBefore('?') == page.redirectUri && queryOf(substringAfter('?', "").substringBefore('#'), "state") == state

    /** The phone can lose the computer while the browser is in front, and an address works once: ask before it is sent again. */
    private suspend fun finish(host: HostWorkspace, connectors: ComposerConnectors, url: String, started: ConnectorSignIn, address: String): Boolean {
        val first = connectors.finishSignIn(address)
        if ((first as? ConnectorAnswer.Failed)?.code != WorkspaceCodes.UNREACHABLE) return first is ConnectorAnswer.Ok
        withTimeoutOrNull(RECONNECT_WAIT) { sessions.links.map { it[host.hostId] }.first { it is LinkState.Connected } } ?: return false
        if ((connectors.signedIn(url, started) as? ConnectorAnswer.Ok)?.value == true) return true
        return connectors.finishSignIn(address) is ConnectorAnswer.Ok
    }

    /** Gives [chat] the connectors of now, or calls [onAsk]: it works in the background and [mayStopWork] is not said yet. */
    internal fun restart(host: HostWorkspace, chat: ChatSummary, gate: SwitchGateInputs, agentName: String, mayStopWork: Boolean, onAsk: () -> Unit) {
        val connectors = host.composerConnectors ?: return
        viewModelScope.launch {
            when (val result = connectors.restart(chat, gate, mayStopWork)) {
                is RestartResult.Restarted -> {
                    say(host, listOfNotNull("Chat restarted", result.notice).joinToString(". "), error = result.notice != null)
                    started(host, agentName, result.connectors)
                }
                is RestartResult.Blocked -> say(host, result.block.reason)
                RestartResult.StopsWork -> onAsk()
                is RestartResult.Failed -> say(
                    host,
                    if (result.closed) "The chat closed and did not open again. Send a message to open it." else "Couldn't restart the chat. Try again.",
                    error = true,
                )
            }
        }
    }

    /** Says what a chat on [agentName] had to start without; the same thing about an agent only once. */
    internal fun started(host: HostWorkspace, agentName: String, connectors: LaunchConnectors) {
        if (!shows(host)) return
        if (connectors.listUnread) return say(host, "This chat has no connectors: their list could not be read.", error = true)
        val left = connectors.skipped
        if (left.isEmpty() || !told.add(Triple(host.hostId, agentName, left.mapTo(HashSet()) { it.id }))) return
        val what = left.singleOrNull()?.name ?: "${left.size} of your connectors"
        say(host, "$agentName cannot use $what, so this chat does not have ${if (left.size == 1) "it" else "them"}.")
    }

    private var toasts = 0L

    private fun shows(host: HostWorkspace) = sessions.workspace.value?.hostId == host.hostId

    /** Says [text] about [host], unless the person is on another computer by now. With [undo] it can be taken back. */
    internal fun say(host: HostWorkspace, text: String, error: Boolean = false, undo: (() -> Unit)? = null) {
        if (!shows(host)) return
        action = undo
        _toast.value = ToastMessage(++toasts, text, action = "Undo".takeIf { undo != null }, error = error)
    }

    private companion object {
        const val THE_COMPUTER = "the computer"
        val ACTION_FOLLOWS = 100.milliseconds
        val RECONNECT_WAIT = 30.seconds

        /** `src-tauri/src/web/mcp_oauth_api.rs` keeps a sign-in as long. */
        val SIGN_IN_LIFE = 5.minutes
    }
}

/**
 * [this] with what the open chat's restart needs: only its own model knows what the chat is doing. [asks]: a restart
 * just found work in the background, which [check] can still miss.
 */
internal fun ConnectorsUiState.restartable(asks: Boolean, check: () -> RestartCheck): ConnectorsUiState {
    val previous = chat as? ChatConnectorsUi.Previous ?: return this
    if (previous.restart == RestartUi.Restarting) return this
    val restart = when (val now = check()) {
        is RestartCheck.Ready -> RestartUi.Ready(now.stopsBackgroundWork || asks, asks)
        is RestartCheck.Blocked -> RestartUi.Blocked(now.block.reason)
    }
    return copy(chat = ChatConnectorsUi.Previous(restart))
}
