package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.connectors.ConnectorAnswer
import dev.usetroupe.android.core.data.connectors.ConnectorIcon
import dev.usetroupe.android.core.data.connectors.ConnectorRemoval
import dev.usetroupe.android.core.data.connectors.ConnectorSave
import dev.usetroupe.android.core.data.connectors.ConnectorStatus
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.connectors.KeyEdit
import dev.usetroupe.android.core.data.connectors.LaunchEdit
import dev.usetroupe.android.core.data.connectors.Typed
import dev.usetroupe.android.core.data.connectors.authorization
import dev.usetroupe.android.core.data.connectors.changed
import dev.usetroupe.android.core.data.connectors.facts
import dev.usetroupe.android.core.data.connectors.hasKey
import dev.usetroupe.android.core.data.connectors.linkTo
import dev.usetroupe.android.core.data.connectors.looksLikeVariable
import dev.usetroupe.android.core.data.connectors.nameFor
import dev.usetroupe.android.core.data.connectors.otherHeaders
import dev.usetroupe.android.core.data.connectors.review
import dev.usetroupe.android.core.data.connectors.warningWords
import dev.usetroupe.android.core.data.connectors.webAddress
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.model.AgentCapabilities
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.settings.ComputerStatus
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.connectors.ConnectorForm
import dev.usetroupe.android.feature.settings.connectors.ConnectorListUi
import dev.usetroupe.android.feature.settings.connectors.ConnectorsCopy
import dev.usetroupe.android.feature.settings.connectors.ConnectorsEvent
import dev.usetroupe.android.feature.settings.connectors.ConnectorsUi
import dev.usetroupe.android.feature.settings.connectors.FormEvent
import dev.usetroupe.android.feature.settings.connectors.ReviewUi
import dev.usetroupe.android.feature.settings.connectors.SignInStep
import dev.usetroupe.android.session.HostWorkspace
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The connector pages in Settings: the list, one connector, its address and key, and a new one by
 * its link. Switches, sign-ins and the notes are [shared] with the composer, so a sign-in goes on
 * wherever the person is.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorPagesViewModel(
    private val workspace: StateFlow<HostWorkspace?>,
    private val computer: StateFlow<SettingsComputer?>,
    private val shared: ConnectorsViewModel,
) : ViewModel() {
    private data class Facts(val statuses: Map<String, ConnectorStatus>, val logos: Map<String, ConnectorIcon>, val signIn: SignInNow?, val tells: Boolean?)

    private data class Agents(val entries: List<ComposerAgentEntry>, val known: Map<String, AgentCapabilities>)

    /** The pages with the computer they are of. */
    private val shown: Flow<Pair<String?, ConnectorsUi>> = workspace.flatMapLatest { ws ->
        val connectors = ws?.connectors ?: return@flatMapLatest flowOf(null to ConnectorsUi())
        val facts = combine(connectors.health.statuses, connectors.health.logos, shared.signIn, connectors.health.tells, ::Facts)
        val agents = combine(ws.agentEntries, connectors.capabilities, ::Agents)
        combine(connectors.list.state, facts, agents) { state, known, all -> ws.hostId to ConnectorsUi(list = state.shown(ws.hostId, known, all), saysNothing = known.tells == false) }
    }

    /** Eagerly, so a page that opens never shows what the last computer had. */
    val state: StateFlow<ConnectorsUi> = combine(computer, shown) { now, (hostId, ui) ->
        if (now?.id == hostId) ui.copy(computer = now) else ConnectorsUi(computer = now)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, ConnectorsUi())

    private fun ConnectorsState.shown(hostId: String, facts: Facts, agents: Agents): ConnectorListUi = when (this) {
        ConnectorsState.Loading -> ConnectorListUi.Loading
        ConnectorsState.Unreadable -> ConnectorListUi.Unreadable
        is ConnectorsState.Ready -> ConnectorListUi.Ready(
            connectors.map { connector ->
                val signIn = facts.signIn?.takeIf { it.hostId == hostId && it.connectorId == connector.id }
                ConnectorsMapping.connector(
                    connector,
                    status = facts.statuses[connector.id],
                    logo = facts.logos[connector.id]?.dataUri,
                    signIn = when {
                        signIn == null -> SignInStep.None
                        signIn.finishing -> SignInStep.Finishing
                        signIn.inBrowser -> SignInStep.InBrowser
                        else -> SignInStep.Opening
                    },
                    works = ConnectorsMapping.worksWith(connector, agents.entries, agents.known),
                )
            },
        )
    }

    /** What a form is about: it stays with the computer it was opened on. */
    private class Place(val workspace: HostWorkspace, val connectors: HostConnectors, val editing: Connector?)

    private data class Open(val place: Place, val form: ConnectorForm, val launch: ConnectorLaunch.Remote? = null, val name: String = "")

    private val open = MutableStateFlow<Open?>(null)

    val form: StateFlow<ConnectorForm> = open.map { it?.form ?: ConnectorForm() }.stateIn(viewModelScope, SharingStarted.Eagerly, ConnectorForm())

    private val _saved = Channel<Unit>(capacity = 1, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The form is in the list: its page can close. */
    val saved: Flow<Unit> = _saved.receiveAsFlow()

    init {
        // What was typed for one computer is not for the next.
        viewModelScope.launch { workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect { open.value = null } }
    }

    /**
     * Has the computer tell about its connectors, for as long as a page shows them. The list is read
     * once more too: the computer saves what an agent installs without telling (`ConnectorsRepository.refresh`).
     */
    suspend fun whileShown(): Unit = workspace.collectLatest { ws ->
        val connectors = ws?.connectors ?: return@collectLatest
        val reachable = computer.map { now -> now?.takeIf { it.id == ws.hostId }?.let { it.status to (it.watch != null) } }.distinctUntilChanged()
        coroutineScope {
            launch { shared.shownInSettings(ws.hostId) }
            launch {
                reachable.collectLatest { now ->
                    if (now?.first != ComputerStatus.Online) return@collectLatest
                    connectors.list.refresh()
                    combine(connectors.list.state, shared.dark, ::Pair).distinctUntilChanged().collect { (state, dark) ->
                        (state as? ConnectorsState.Ready)?.connectors?.takeIf { it.isNotEmpty() }?.let { connectors.health.look(it, dark) }
                    }
                }
            }
        }
    }

    fun onEvent(event: ConnectorsEvent) {
        when (event) {
            is ConnectorsEvent.Switch -> shared.onEvent(ConnectorEvent.Switch(event.id, event.on))
            is ConnectorsEvent.SignIn -> shared.onEvent(ConnectorEvent.SignIn(event.id))
            is ConnectorsEvent.TryAgain -> shared.onEvent(ConnectorEvent.TryAgain(event.id))
            is ConnectorsEvent.PasteAddress -> shared.paste(event.text)
            is ConnectorsEvent.Remove -> remove(event.id)
        }
    }

    private fun remove(id: String) {
        val ws = workspace.value ?: return
        val connectors = ws.connectors ?: return
        val connector = connectors.find(id) ?: return
        val name = connector.name
        val on = computer.value?.takeIf { it.id == ws.hostId }?.name ?: "the computer"
        viewModelScope.launch {
            val signIn = async { (connector.launch as? ConnectorLaunch.Remote)?.let { connectors.services.keepsSignIn(it.url) } }
            when (val removal = connectors.list.remove(id)) {
                is ConnectorRemoval.Failed -> shared.say(ws, "Couldn't save. $name is still there.", error = true)
                is ConnectorRemoval.Removed -> {
                    val undo = removal.undo
                    // The computer keeps it, as when a connector is removed on the computer itself.
                    val stays = withTimeoutOrNull(SIGN_IN_WAIT) { signIn.await() } == ConnectorAnswer.Ok(true)
                    shared.say(
                        ws,
                        if (stays) "$name is removed. Its sign-in stays on $on." else "$name is removed",
                        undo = undo?.let {
                            {
                                viewModelScope.launch {
                                    if (connectors.list.putBack(it) !is ConnectorSave.Saved) shared.say(ws, "Couldn't put $name back. Try again.", error = true)
                                }
                            }
                        },
                    )
                }
            }
            signIn.cancel()
        }
    }

    /** Whether the form of a new link is open. */
    val typesLink: Boolean get() = open.value?.let { it.place.editing == null } == true

    /** A blank form for a new link. */
    fun startLink() {
        val ws = workspace.value ?: return
        open.value = Open(Place(ws, ws.connectors ?: return, editing = null), ConnectorForm())
    }

    /** The form of [id], unless it is open. False when there is no such server on the web. */
    fun startEdit(id: String): Boolean {
        val ws = workspace.value ?: return false
        val connectors = ws.connectors ?: return false
        val connector = connectors.find(id) ?: return false
        val launch = connector.launch as? ConnectorLaunch.Remote ?: return false
        open.value = Open(
            Place(ws, connectors, connector),
            ConnectorForm(id = id, name = connector.name, address = launch.url, keySaved = launch.hasKey, otherHeaders = launch.otherHeaders),
        )
        return true
    }

    /** The page of the form of [id] is gone, null for a new link, and what was typed goes with it. */
    fun leaveForm(id: String?) = open.update { now -> now.takeUnless { it?.place?.editing?.id == id } }

    fun onForm(event: FormEvent) {
        when (event) {
            is FormEvent.Name -> type { it.copy(name = event.text, nameProblem = null) }
            is FormEvent.Address -> type { it.copy(address = event.text, addressProblem = null, nameHint = nameFor(event.text).takeIf { _ -> it.id == null }) }
            is FormEvent.Key -> type { it.copy(key = event.text, dropKey = false, keyProblem = null, keyIsVariable = looksLikeVariable(event.text)) }
            is FormEvent.DropKey -> type { it.copy(dropKey = event.drop) }
            FormEvent.Submit -> submit()
            FormEvent.Approve -> approve()
            FormEvent.CloseReview -> open.update { now -> if (now == null || now.form.saving) now else now.copy(form = now.form.copy(review = null)) }
        }
    }

    private fun type(change: (ConnectorForm) -> ConnectorForm) = open.update { now -> if (now == null || now.form.saving) now else now.copy(form = change(now.form).copy(problem = null)) }

    private fun submit() {
        val now = open.value ?: return
        val form = now.form
        if (form.saving || form.review != null) return
        val before = now.place.editing
        val saved = before?.launch as? ConnectorLaunch.Remote
        // An address that stays as it is may be one the phone would not take, unless a new key goes there.
        val same = saved?.url?.takeIf { it == form.address && (form.key.isBlank() || webAddress(it) is Typed.Ok) }
        val address = if (same != null) Typed.Ok(same) else webAddress(form.address)
        val key = authorization(form.key)
        val name = form.name.trim().ifEmpty { form.nameHint.orEmpty() }
        val nameProblem = when {
            name.isEmpty() -> "Fill in a name."
            now.place.connectors.list.nameTaken(name, except = before?.id) -> "Another connector has this name. Agents tell them apart by it."
            else -> null
        }
        if (address !is Typed.Ok || key !is Typed.Ok || nameProblem != null) {
            type { it.copy(nameProblem = nameProblem, addressProblem = (address as? Typed.Wrong)?.words, keyProblem = (key as? Typed.Wrong)?.words) }
            return
        }
        val typed = key.value
        val launch = saved?.changed(
            address.value,
            when {
                typed != null -> KeyEdit.Replace(typed)
                form.dropKey -> KeyEdit.Remove
                else -> KeyEdit.Keep
            },
        ) ?: linkTo(address.value, typed)
        // Only the name, which starts nothing and sends nothing.
        if (launch == saved) return if (name == before?.name) close() else save(now.copy(launch = null, name = name))
        val ready = now.copy(launch = launch, name = name)
        val computer = computer.value?.name ?: "the computer"
        val review = launch.review()
        open.value = ready.copy(
            form = form.copy(
                review = ReviewUi(
                    title = (if (before == null) ConnectorsCopy.INSTALL_TITLE else ConnectorsCopy.CHANGE_TITLE).replace("{name}", name),
                    facts = review.facts(computer, "Its page shows its tools once $computer has connected to it."),
                    warnings = review.warningWords(computer),
                    approve = if (before == null) ConnectorsCopy.ADD else ConnectorsCopy.SAVE,
                ),
            ),
        )
    }

    private fun approve() {
        val now = open.value ?: return
        if (now.form.review != null && !now.form.saving) save(now)
    }

    private fun save(now: Open) {
        val place = now.place
        open.value = now.copy(form = now.form.copy(saving = true, review = now.form.review?.copy(saving = true, problem = null)))
        viewModelScope.launch {
            val before = place.editing
            val result = if (before == null) {
                place.connectors.list.add(now.name, checkNotNull(now.launch))
            } else {
                place.connectors.list.edit(before.id, now.name.takeIf { it != before.name }, now.launch?.let { LaunchEdit(before.launch, it) })
            }
            val mine = open.value?.place === place
            when (result) {
                is ConnectorSave.Saved -> {
                    shared.say(place.workspace, if (before == null) "${now.name} is added. The next chat can use it." else "Saved. The next chat uses it.")
                    if (mine) close()
                }
                ConnectorSave.Gone -> {
                    shared.say(place.workspace, "${now.name} was removed on another device.")
                    if (mine) close()
                }
                ConnectorSave.Changed -> {
                    val words = "${now.name} changed on another device meanwhile. This is what it has now. Make your change again."
                    if (mine && before != null && startEdit(before.id)) {
                        open.update { it?.copy(form = it.form.copy(name = if (now.name == before.name) it.form.name else now.name, problem = words)) }
                    } else {
                        shared.say(place.workspace, "Couldn't save ${now.name}. It changed on another device.", error = true)
                        if (mine) close()
                    }
                }
                is ConnectorSave.Failed -> {
                    val words = "${computer.value?.name ?: "The computer"} did not save it. Try again."
                    if (mine) {
                        open.update { it?.copy(form = it.form.copy(saving = false, problem = words.takeIf { _ -> it.form.review == null }, review = it.form.review?.copy(saving = false, problem = words))) }
                    } else {
                        shared.say(place.workspace, "Couldn't save ${now.name}.", error = true)
                    }
                }
            }
        }
    }

    private fun close() {
        open.value = null
        _saved.trySend(Unit)
    }

    private fun HostConnectors.find(id: String): Connector? = (list.state.value as? ConnectorsState.Ready)?.connectors?.firstOrNull { it.id == id }

    private companion object {
        /** The notice of a removal waits this long to hear of a sign-in. */
        val SIGN_IN_WAIT = 2.seconds
    }
}
