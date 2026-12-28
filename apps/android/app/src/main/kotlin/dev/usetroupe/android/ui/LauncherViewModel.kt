package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.core.data.session.LaunchPicksStore
import dev.usetroupe.android.core.data.workspace.ProjectWorktrees
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.Worktree
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.TargetDrafts
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.LauncherConnector
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherProject
import dev.usetroupe.android.feature.chat.composer.LauncherRecentChat
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.LauncherWorkspace
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.RecentStatus
import dev.usetroupe.android.feature.chat.composer.WorkspaceMode
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.projects.shell.RowStatus
import dev.usetroupe.android.feature.projects.shell.ShellTitles
import dev.usetroupe.android.feature.projects.shell.rowTime
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonPrimitive

/** Where the launcher goes next. */
sealed interface LauncherNav {
    data object Close : LauncherNav

    /** Send: show the chat that is starting ([LauncherViewModel.starts]) in place of the launcher. */
    data class Starting(val startId: String) : LauncherNav

    /** A recent chat was tapped: show it in place of the launcher. */
    data class OpenChat(val chatId: String) : LauncherNav

    /** The Settings pages for agents and accounts; Back comes back here. */
    data object Agents : LauncherNav

    data object Accounts : LauncherNav
}

private data class LauncherLocal(
    /** Null: a quick chat. */
    val projectId: String? = null,
    val draft: ComposerDraft = ComposerDraft(),
    val sheet: LauncherSheet? = null,
    val agentKey: String? = null,
    /** The model, effort and mode picked for the next chat; a null in it follows the agent. */
    val picks: LaunchPicks? = null,
    val place: PlacePick = PlacePick(),
    val pickerOpen: Boolean = false,
    val pickerPath: List<ModelSheetRoute> = emptyList(),
    val pickerQuery: String = "",
    val error: String? = null,
    /** Where a new chat that did not start left its message, when that is not the composer on screen. */
    val savedIn: String? = null,
    val assist: AssistLocal = AssistLocal(),
) {
    /** The picks made on [agentId]. A computer without that agent shows another one, which takes none of them. */
    fun picksOn(agentId: String): LaunchPicks = picks?.takeIf { it.agentId == agentId } ?: LaunchPicks(agentId)

    val field: TargetDrafts.Field get() = TargetDrafts.Field(projectId, draft)

    /** Shows [draft], which nobody typed here just now. */
    fun showing(draft: ComposerDraft): LauncherLocal = copy(draft = draft, assist = assist.copy(untouched = true))
}

private data class LauncherData(
    val projects: ProjectsState = ProjectsState(),
    val entries: List<ComposerAgentEntry> = emptyList(),
    val chats: List<ChatSummary> = emptyList(),
)

/** What [chatId] on [host] runs with. */
private data class LastUsed(val host: HostWorkspace, val chatId: SessionId, val controls: SessionControls)

/**
 * The worktrees of the project at [path] on [host]; null [found] is not a repository, or a computer
 * that cannot say. A phone that may only look ([canChange] false) makes no new one.
 */
private data class Places(val host: HostWorkspace, val path: String, val found: ProjectWorktrees?, val canChange: Boolean)

private data class PlacesTarget(val host: HostWorkspace?, val path: String?, val link: LinkState?, val read: Int)

/** What the computer knows of the picked agent and project besides the lists in [LauncherData]. */
private data class HostFacts(
    val computer: String? = null,
    val branch: String? = null,
    val last: LastUsed? = null,
    val catalog: Pair<HostWorkspace, SessionControls?>? = null,
    val places: Places? = null,
    val accounts: AccountsState? = null,
)

/**
 * The new-chat launcher: pick a project and an agent, type, Send. Nothing is created until
 * Send ([LauncherEvent.Launch]); then W2 `newChat` spawns (or reuses) the agent, creates the
 * session and sends the draft as its first prompt. Never an empty chat first: until then the chat
 * is a [ChatStart], which the chat screen shows with the message in it. Above the
 * composer it lists the target's latest chats from the chat index the shell reads too. Home's
 * composer runs on the same state.
 *
 * A project chat can also run in one of the project's worktrees, or in a new one that is made on
 * Send, before the agent starts ([LaunchPlace]).
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LauncherViewModel(
    private val sessions: SessionPort,
    private val clock: () -> Long = System::currentTimeMillis,
    /** The shown computer's name, for the hero line and the strip. */
    computerName: Flow<String?> = flowOf(null),
    /** Keeps the unsent message of each project, and of none, while the app is closed. */
    private val drafts: DraftKeeper? = null,
    private val lastPicks: LaunchPicksStore = InMemoryLaunchPicksStore(),
    /** Where the chats a first message names are put into words. */
    private val compute: CoroutineDispatcher = Dispatchers.Default,
    private val connectors: ConnectorsViewModel? = null,
) : ViewModel() {
    private val local = MutableStateFlow(LauncherLocal())
    private val targets = drafts?.let {
        TargetDrafts(it, host = { sessions.activeHostId.value }, field = { local.value.field }) { draft -> local.update { l -> l.showing(draft) } }
    }

    init {
        // The starts of an earlier window ended with it, also when the app itself went on.
        if (drafts != null) viewModelScope.launch { drafts.returnStarts() }
        if (targets != null) viewModelScope.launch { targets.keep(local.map { it.field }.distinctUntilChanged()) }
    }

    /** Somebody opened the launcher; also before the first computer is there. */
    private var opened = false

    private val _nav = MutableSharedFlow<LauncherNav>(extraBufferCapacity = 4, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<LauncherNav> = _nav.asSharedFlow()

    private val _starts = MutableStateFlow<Map<String, ChatStart>>(emptyMap())

    /**
     * The new chats on their way, by [ChatStart.id]. One that failed leaves, with its draft back in
     * the launcher; one that started stays until the next one does, so its screen can find its chat.
     */
    val starts: StateFlow<Map<String, ChatStart>> = _starts.asStateFlow()

    init {
        // What was picked for one computer, a yes to Bypass above all, says nothing about another.
        viewModelScope.launch {
            sessions.workspace.mapNotNull { it?.hostId }.distinctUntilChanged().collect {
                local.update { l -> l.copy(picks = null, place = PlacePick()).let { if (opened) it.recalling(l.projectId) else it } }
            }
        }
    }

    private val data = sessions.workspace.flatMapLatest { ws ->
        if (ws == null) flowOf(LauncherData()) else combine(ws.projects, ws.agentEntries, ws.chats) { p, e, c -> LauncherData(p, e, c) }
    }

    /** Before Send there is no chat, so `@` searches the picked project and skills are the project's. */
    private val assistSource = ComposerAssistSource(
        viewModelScope,
        combine(sessions.workspace, data, local.map { it.projectId to it.agentKey }.distinctUntilChanged()) { ws, d, (projectId, agentKey) ->
            val path = projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
            AssistTarget(ws, searchRoot = path, skillsRoot = path, agent = selectedEntry(d.entries, agentKey))
        },
        local.map { AssistLook(it.draft, it.assist) },
        computerName,
        connectors,
    )

    /** The picked project's current branch (`POST /git/commit-context`); null off a repository. */
    private val branch: Flow<String?> = combine(sessions.workspace, data, local.map { it.projectId }) { ws, d, projectId ->
        ws to projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
    }.distinctUntilChanged().mapLatest { (ws, path) ->
        if (ws == null || path == null) null else (ws.files.commitContext(path) as? WorkspaceResult.Ok)?.value?.branch
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /**
     * What the picked agent's newest chat on this host runs with. The host lists an agent's models
     * only with a session, so this is what lets the pill name the model and effort before Send.
     */
    private val lastUsed: StateFlow<LastUsed?> = combine(sessions.workspace, data, local.map { it.agentKey }.distinctUntilChanged()) { ws, d, key ->
        ws to newestChat(d.chats, selectedEntry(d.entries, key))
    }.distinctUntilChanged().transformLatest<_, LastUsed?> { (ws, chatId) ->
        if (ws == null || chatId == null) {
            emit(null)
            return@transformLatest
        }
        // The phone keeps the controls of a chat it closed, and they no longer follow the host, so
        // they only fill in until the stored ones arrive.
        val held = ws.controls(chatId)
        val first = held.value
        if (first.known) emit(LastUsed(ws, chatId, first))
        val stored = ws.storedControls(chatId)?.takeIf { it.known }
        if (stored != null || !first.known) emit(stored?.let { LastUsed(ws, chatId, it) })
        emitAll(held.dropWhile { it == first }.filter { it.known }.map { LastUsed(ws, chatId, it) })
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    /** What this phone keeps of the picked agent's models, efforts and modes, for an agent with no chat to tell. */
    private val catalog: Flow<Pair<HostWorkspace, SessionControls?>?> = combine(sessions.workspace, data, local.map { it.agentKey }.distinctUntilChanged()) { ws, d, key ->
        ws to selectedEntry(d.entries, key)?.configId
    }.distinctUntilChanged().flatMapLatest { (ws, configId) ->
        if (ws == null || configId == null) return@flatMapLatest flowOf(null)
        ws.agentCatalogs
            .onStart { viewModelScope.launch { ws.loadCatalog(configId) } }
            .map { ws to it[configId] }
            .distinctUntilChanged()
    }

    /** Counts up to have the worktrees read again: another device or an agent can have made one. */
    private val placesRead = MutableStateFlow(0)

    /** Read again after a reconnect too; what was read before stays until the new answer. */
    private val places: Flow<Places?> = combine(sessions.workspace, data, local.map { it.projectId }, sessions.links, placesRead) { ws, d, projectId, links, read ->
        PlacesTarget(ws, projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path, ws?.let { links[it.hostId] }, read)
    }.distinctUntilChanged().transformLatest { (ws, path, link) ->
        if (ws == null || path == null) return@transformLatest emit(null)
        if (link !is LinkState.Connected) return@transformLatest
        emit(Places(ws, path, (ws.worktrees?.load(path) as? WorkspaceResult.Ok)?.value, link.write))
    }

    /** The accounts of the picked agent; the project's own one runs the next chat. */
    private val accounts: Flow<AccountsState?> = combine(sessions.workspace, data, local.map { it.agentKey }.distinctUntilChanged()) { ws, d, key ->
        ws to AccountProvider.forConfig(selectedEntry(d.entries, key)?.configId)
    }.distinctUntilChanged().flatMapLatest { (ws, provider) -> provider?.let { ws?.accountsOf(it) } ?: flowOf(null) }

    private val hostFacts = combine(computerName, branch, lastUsed, catalog.onStart { emit(null) }, places.onStart { emit(null) }) { computer, branch, last, catalog, places ->
        HostFacts(computer, branch, last, catalog, places)
    }.combine(accounts) { facts, accounts -> facts.copy(accounts = accounts) }

    /** The agents asked what they offer, by computer and config id. One that has answered is in the catalogs instead. */
    private val asks = MutableStateFlow<Map<Pair<String, String>, Ask>>(emptyMap())

    val state: StateFlow<LauncherUiState> = combine(data, local, sessions.workspace, assistSource.menus, hostFacts) { d, l, ws, menus, facts ->
        stateOf(d, l, ws, menus, facts)
    }.combine(asks) { state, asks ->
        state.copy(picker = state.picker.asking(asks[sessions.workspace.value?.hostId to state.picker.agentId]))
    }.combine(_starts) { state, starts ->
        state.copy(starting = starts.values.any { it.startedAs == null })
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), LauncherUiState(projectName = null, picker = ChatViewModel.emptyPicker()))

    /**
     * Opens the launcher on [projectId], or a quick chat when null, with the draft that waits there
     * ([TargetDrafts]). The agent, model, effort and mode picks follow, unless the target has its own
     * from last time. A [draft] replaces the waiting one, as a starter does.
     */
    fun open(projectId: String?, draft: String? = null) {
        if (opened && local.value.projectId == projectId && draft == null) {
            local.update { it.showing(it.draft) }
            return
        }
        if (draft != null) targets?.replaced(projectId)
        target(projectId) { kept -> draft?.let(::ComposerDraft) ?: kept }
    }

    /**
     * Home is on screen and now starts chats in [projectId]: its project arrived, or a chip was
     * tapped. Words typed on Home before that have no project yet, so they go along.
     */
    fun turnHome(projectId: String?) {
        val now = local.value.projectId
        when {
            now == projectId -> Unit
            now == null && targets?.typed == true -> onEvent(LauncherEvent.PickProject(projectId))
            else -> open(projectId)
        }
    }

    /** Opens the launcher on [projectId] with [file] picked after what is already typed there. */
    fun mention(projectId: String, file: FileMention) = target(projectId) { it.pickAtEnd(file.token) }

    private fun target(projectId: String?, draft: (ComposerDraft) -> ComposerDraft) {
        opened = true
        val stays = local.value.projectId == projectId
        if (!stays) targets?.leave()
        local.update {
            LauncherLocal(projectId = projectId, agentKey = it.agentKey, picks = it.picks)
                .recalling(projectId)
                .showing(draft(if (stays) it.draft else ComposerDraft()))
        }
    }

    /** What was picked last in [projectId], else the picks so far, without a yes to Bypass that was for another folder. */
    private fun LauncherLocal.recalling(projectId: String?): LauncherLocal {
        val last = sessions.workspace.value?.let { lastPicks.last(it.hostId, projectId) } ?: return copy(picks = picks?.withoutRisk())
        return copy(agentKey = last.agentId, picks = last.withoutRisk())
    }

    fun onEvent(event: LauncherEvent) {
        // The first tap took the draft; the state behind a second one can still show it.
        if (event == LauncherEvent.Launch && local.value.draft.isBlank) return
        val current = state.value
        val next = current.reduce(event)
        local.update { l ->
            l.copy(
                draft = next.draft,
                sheet = next.sheet,
                pickerOpen = next.picker.sheetOpen,
                pickerPath = next.picker.path,
                pickerQuery = next.picker.query,
                assist = next.assist.local,
            )
        }
        when (event) {
            is LauncherEvent.Assist -> {
                assistSource.onEvent(event.event)
                (event.event as? AssistEvent.Connectors)?.let { connectors?.onEvent(it.event) }
            }
            LauncherEvent.Close -> _nav.tryEmit(LauncherNav.Close)
            is LauncherEvent.PickProject -> {
                targets?.picked(event.projectId)
                local.update {
                    if (it.projectId == event.projectId) {
                        it
                    } else {
                        it.copy(projectId = event.projectId, place = PlacePick(), error = null, savedIn = null).recalling(event.projectId)
                    }
                }
            }
            LauncherEvent.OpenProjects, LauncherEvent.OpenWorkspace -> placesRead.update { it + 1 }
            LauncherEvent.UseProjectFolder, is LauncherEvent.UseWorktree, LauncherEvent.UseNewWorktree -> pickPlace(next.workspace)
            is LauncherEvent.PickBase -> local.update { it.copy(place = it.place.copy(base = next.workspace?.baseBranch, createId = WorktreeApi.newCommandId(), picked = true)) }
            is LauncherEvent.NameNewWorktree -> local.update { it.copy(place = it.place.copy(typedBranch = event.text, createId = WorktreeApi.newCommandId(), picked = true)) }
            is LauncherEvent.Picker -> when (val e = event.event) {
                is ModelPickerEvent.PickAgent -> {
                    local.update { it.copy(agentKey = e.agentId, picks = null, error = null) }
                    askIfUnknown()
                    AccountProvider.forConfig(e.agentId)?.let(::loadAccounts)
                }
                is ModelPickerEvent.SelectModel -> pick(current) { it.copy(modelId = e.modelId) }
                // Before a chat starts the picker offers the mode and the effort.
                is ModelPickerEvent.SetOption -> pick(current) {
                    if (e.optionId == ChatMapping.MODE_OPTION_ID) it.copy(modeId = e.value) else it.copy(effort = e.value)
                }
                ModelPickerEvent.Open -> {
                    askIfUnknown()
                    AccountProvider.forConfig(current.picker.agentId)?.let(::loadAccounts)
                }
                ModelPickerEvent.OpenAgents -> _nav.tryEmit(LauncherNav.Agents)
                ModelPickerEvent.OpenAccounts -> _nav.tryEmit(LauncherNav.Accounts)
                is ModelPickerEvent.ListAction -> if (e.label == OPEN_AGENTS) onEvent(LauncherEvent.Picker(ModelPickerEvent.OpenAgents)) else askIfUnknown()
                ModelPickerEvent.OpenMode -> askIfUnknown()
                else -> Unit
            }
            LauncherEvent.Launch -> if (current.canLaunch) {
                when (val composed = current.draft.prompt(current.assist.skills)) {
                    ComposeResult.Empty -> Unit
                    is ComposeResult.MissingSkill -> local.update { it.copy(error = composed.message) }
                    is ComposeResult.Ready -> launch(composed.prompt, current, restore = current.draft)
                }
            }
            // A chat that did not start left its message in the field, so that is what Retry sends.
            is LauncherEvent.BannerActionTapped -> when {
                event.label == OPEN_AGENTS -> _nav.tryEmit(LauncherNav.Agents)
                event.label != "Retry" -> Unit
                local.value.error != null && current.canLaunch -> onEvent(LauncherEvent.Launch)
                else -> viewModelScope.launch { sessions.workspace.value?.refresh() }
            }
            is LauncherEvent.OpenRecent -> _nav.tryEmit(LauncherNav.OpenChat(event.chatId))
            else -> Unit
        }
    }

    private fun loadAccounts(provider: AccountProvider) {
        val ws = sessions.workspace.value ?: return
        viewModelScope.launch { ws.loadAccounts(provider) }
    }

    private fun pick(shown: LauncherUiState, change: (LaunchPicks) -> LaunchPicks) =
        local.update { it.copy(picks = change(it.picksOn(shown.picker.agentId))) }

    private fun pickPlace(shown: LauncherWorkspace?) {
        val place = when (shown?.mode) {
            null -> return
            WorkspaceMode.Current -> LaunchPlace.Folder
            WorkspaceMode.New -> LaunchPlace.New
            WorkspaceMode.Existing -> shown.worktree?.let { LaunchPlace.Existing(Worktree(it.name, it.branch, it.path)) } ?: return
        }
        local.update { it.copy(place = it.place.copy(place = place, picked = true), error = null) }
    }

    /**
     * Has the picked agent say what it offers when the phone does not know. It starts the agent, so
     * only a pick of the agent or a look at its models does it. It needs a project's folder, and a
     * phone that may start agents.
     */
    private fun askIfUnknown() {
        val ws = sessions.workspace.value ?: return
        val l = local.value
        val entry = selectedEntry(ws.agentEntries.value, l.agentKey)?.takeIf { it.ready } ?: return
        val project = l.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }?.takeIf { it.path != null } ?: return
        val key = ws.hostId to entry.configId
        if (!canChange(ws) || asks.value[key] == Ask.Asking) return
        viewModelScope.launch {
            // What the phone keeps may still be on its way.
            ws.loadCatalog(entry.configId)
            val chat = newestChat(ws.chats.value, entry)
            val known = ws.agentCatalogs.value[entry.configId]
                ?: lastUsed.value?.takeIf { it.host === ws && it.chatId == chat }?.controls
                ?: chat?.let { ws.storedControls(it) }
            if (known?.known == true || asks.value[key] == Ask.Asking) return@launch
            asks.update { it + (key to Ask.Asking) }
            val answer = ws.askAgent(project, entry)
            asks.update { if (answer is AskResult.Failed) it + (key to Ask.Failed(answer.message)) else it - key }
        }
    }

    private fun canChange(ws: HostWorkspace): Boolean = (sessions.links.value[ws.hostId] as? LinkState.Connected)?.write == true

    /**
     * Starts the chat on exactly what the pill shows ([shown]). The chat shows at once, with
     * [prompt] in it; [restore] comes back to its project when it does not start.
     */
    private fun launch(prompt: OutgoingPrompt, shown: LauncherUiState, restore: ComposerDraft) {
        val ws = sessions.workspace.value ?: return
        val l = local.value
        val entry = selectedEntry(ws.agentEntries.value, l.agentKey) ?: return
        val project = l.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }
        val picker = shown.picker
        val modelId = (picker.models as? ModelListState.Loaded)?.currentModelId
        val (modes, efforts) = picker.options.filterIsInstance<AgentOption.Choice>().partition { it.isMode }
        val modeId = modes.firstOrNull()?.value?.takeIf { it.isNotEmpty() }
        val effort = efforts.firstOrNull()?.let { it.id to JsonPrimitive(it.value) }
        val stage = PendingSend.Stage.Starting(TranscriptAgent(entry.name, ChatMapping.logo(entry)))
        val start = ChatStart.of(prompt.pending(PendingSend.newTurn(), restore, stage), project, entry, controlsNow(ws, entry, l), ws.hostId, clock())
            .let { it.copy(chat = it.chat.copy(worktreeBranch = l.place.place.branchIn(shown.workspace))) }
        val picks = l.picksOn(entry.configId)
        // The choices leave with the chat: the next one needs its own yes to Bypass and its own worktree.
        local.update { it.copy(draft = ComposerDraft(), picks = it.picks?.withoutRisk(), place = PlacePick(), error = null, savedIn = null) }
        _starts.update { it + (start.id to start) }
        _nav.tryEmit(LauncherNav.Starting(start.id))
        viewModelScope.launch {
            if (sessions.links.value[ws.hostId] !is LinkState.Connected) {
                // Home takes a message while the computer is away. It goes out when the computer is back,
                // and that can be longer than Android lets the app live.
                drafts?.changed(start.sentKey, restore)
                drafts?.flush()
                sessions.links.first { it[ws.hostId] is LinkState.Connected }
                drafts?.changed(start.sentKey, ComposerDraft())
            }
            val worktree = when (val made = worktreeFor(ws, project, l.place, shown.workspace)) {
                is WorkspaceResult.Ok -> made.value
                is WorkspaceResult.Failed -> {
                    // The computer may have made it: Retry has to ask for the same one, also when the default base has changed since.
                    val place = if (made.code == WorkspaceCodes.UNREACHABLE) {
                        l.place.copy(base = shown.workspace?.baseBranch ?: l.place.base)
                    } else {
                        l.place.copy(createId = WorktreeApi.newCommandId())
                    }
                    return@launch failed(start, l.copy(place = place), project?.name, made.worktreeError())
                }
            }
            // A name that was taken got another one.
            val placed = if (worktree == null) start else start.copy(chat = start.chat.copy(cwd = worktree.path, worktreeBranch = worktree.branch))
            _starts.update { it + (start.id to placed) }
            val sent = ws.withMentionedChats(prompt, compute)
            val result = ws.newChat(
                project,
                entry,
                sent.text,
                modelId,
                sent.blocks,
                effort,
                start.send.turnId,
                cwd = worktree?.path,
                modeId = modeId,
                modePicked = modeId != null && modeId == picks.modeId,
            )
            when (result) {
                is NewChatResult.Started -> {
                    _starts.update { all -> all.filterValues { it.startedAs == null } + (start.id to placed.copy(startedAs = result.chatId)) }
                    connectors?.started(ws, entry.name, result.connectors)
                    lastPicks.save(ws.hostId, l.projectId, picks.withoutRisk())
                }
                is NewChatResult.Failed -> {
                    // The worktree is there now, so Retry runs in it and does not make a second one.
                    val place = if (worktree == null) l.place else l.place.copy(place = LaunchPlace.Existing(worktree))
                    failed(start, l.copy(place = place), project?.name, result.message ?: "The agent did not start.")
                }
            }
        }
    }

    /** The worktree the chat runs in, made first when it is a new one; null is the project's folder. */
    private suspend fun worktreeFor(ws: HostWorkspace, project: Project?, pick: PlacePick, shown: LauncherWorkspace?): WorkspaceResult<Worktree?> {
        val path = project?.path
        return when (val place = pick.place) {
            LaunchPlace.Folder -> WorkspaceResult.Ok(null)
            is LaunchPlace.Existing -> WorkspaceResult.Ok(place.worktree)
            LaunchPlace.New -> {
                val api = ws.worktrees
                // A message sent while the computer was away can go out before anybody saw the branches.
                val at = shown ?: path?.let { (api?.load(it) as? WorkspaceResult.Ok)?.value }?.let { workspaceOf(it, pick, ws.chats.value, canChange = true) }
                val base = at?.baseBranch
                // Never the project's folder instead: the user asked for a separate copy.
                if (path == null || api == null || base == null) return WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not list its branches.")
                api.create(path, at.newBranch, base, pick.createId)
            }
        }
    }

    /**
     * [start] did not start for [reason]: its message, and what was typed in it since, go back to the
     * composer of the project it was sent from, also when another one is on screen now.
     *
     * On screen, what was [chosen] for it comes back too, unless the user has picked something since;
     * another Send is no pick. The folder comes back also next to other text, since the message was
     * meant for it. The mode comes only with its folder, and never over a message that is being
     * written. There is only something to try again while its computer is the open one.
     */
    private suspend fun failed(start: ChatStart, chosen: LauncherLocal, projectName: String?, reason: String) {
        val back = start.send.restore.backBefore(drafts?.take(start.draftKey) ?: ComposerDraft())
        val here = sessions.workspace.value?.hostId == start.hostId
        val savedIn = projectName ?: ShellTitles.QUICK_CHAT
        if (drafts == null || local.value.projectId == chosen.projectId) {
            local.update {
                val folder = here && it.projectId == chosen.projectId && !it.place.picked
                it.showing(back.backBefore(it.draft)).copy(
                    error = reason.takeIf { here },
                    savedIn = savedIn.takeUnless { here },
                    place = if (folder) chosen.place else it.place,
                    picks = if (folder && it.draft.isBlank && it.picks == chosen.picks?.withoutRisk()) chosen.picks else it.picks,
                )
            }
        } else {
            drafts.giveBack(DraftKey.of(chosen.projectId), back, start.hostId)
            drafts.flush()
            local.update { if (it.projectId == chosen.projectId) it else it.copy(error = null, savedIn = savedIn) }
        }
        _starts.update { it - start.id }
    }

    /** What a new chat on [entry] runs with. Until the newest chat's own controls arrive, [last] can be an older chat's. */
    private fun controlsOf(last: LastUsed?, catalog: SessionControls?, chats: List<ChatSummary>, entry: ComposerAgentEntry?, l: LauncherLocal): SessionControls =
        offered(entry?.configId, last?.takeIf { it.chatId == newestChat(chats, entry) }?.controls, catalog).with(l.picksOn(entry?.configId.orEmpty()))

    private fun controlsNow(ws: HostWorkspace, entry: ComposerAgentEntry, l: LauncherLocal): SessionControls =
        controlsOf(lastUsed.value?.takeIf { it.host === ws }, ws.agentCatalogs.value[entry.configId], ws.chats.value, entry, l)

    private fun stateOf(d: LauncherData, l: LauncherLocal, ws: HostWorkspace?, menus: AssistMenus, facts: HostFacts): LauncherUiState {
        val connected = ws != null
        val projects = d.projects
        val entries = d.entries
        val entry = selectedEntry(entries, l.agentKey)
        val project = l.projectId?.let { id -> projects.projects.firstOrNull { it.id.value == id } }
        val picker = ChatMapping.picker(
            agentKey = entry?.configId.orEmpty(),
            agentName = entry?.name ?: "Agent",
            controls = controlsOf(
                last = facts.last?.takeIf { it.host === ws },
                catalog = facts.catalog?.takeIf { it.first === ws }?.second,
                chats = d.chats,
                entry = entry,
                l = l,
            ),
            entries = entries,
            enabled = connected,
            emptyChat = true,
        ).let { known ->
            known.copy(
                // No chat on this agent yet: it starts on its default model.
                models = if (known.models is ModelListState.Loaded) known.models else ModelListState.UntilStart,
                // Before a chat starts, one the computer has and nobody saved yet can run it too.
                agents = known.agents.map { if (it.group == AgentGroup.Setup) it.copy(pickable = true) else it },
                account = UsageWords(clock()).use(facts.accounts, project?.id),
                computer = facts.computer,
                sheetOpen = l.pickerOpen,
                path = l.pickerPath,
                query = l.pickerQuery,
            )
        }
        val banner = l.error?.let { LauncherBanner.setupFailed(entry?.name ?: "Agent", "Could not start", it) }
            ?: l.savedIn?.let { LauncherBanner.savedIn(it) }
            ?: ChatMapping.banner(entry)
        return LauncherUiState(
            projectName = project?.name,
            picker = picker,
            draft = l.draft,
            enabled = connected,
            agentReady = entry?.ready == true,
            banner = banner,
            workspace = facts.places
                ?.takeIf { it.host === ws && it.path == project?.path }
                ?.let { places -> places.found?.let { workspaceOf(it, l.place, d.chats, places.canChange) } },
            projects = projects.selectable.filter { it.canStartChats }.map { LauncherProject(it.id.value, it.name) },
            projectId = project?.id?.value,
            sheet = l.sheet,
            recent = recentChats(d.chats, entries, project?.id?.value, clock()),
            assist = ComposerAssist(
                projectName = project?.name,
                canMention = project?.path != null,
                canPickProject = true,
                beforeSession = true,
                local = l.assist,
            ).with(menus),
            computerName = facts.computer,
            branch = facts.branch,
            connectors = menus.connectors?.inUse.orEmpty().map { LauncherConnector(it.id, it.name, it.logo) },
        )
    }

    companion object {
        /** How many recent chats New chat lists. */
        const val RECENT_LIMIT = 3

        /**
         * The latest chats of [projectId] (quick chats when null), newest first. Title, project and
         * quick from the `chat_history` index, status from `chat_activity`, the agent from
         * `stableAgentNamespace` matched to the catalog (`ShellMapping.homeChats`).
         */
        fun recentChats(chats: List<ChatSummary>, entries: List<ComposerAgentEntry>, projectId: String?, now: Long): List<LauncherRecentChat> {
            val agents = entries.associateBy { it.configId }
            return chats
                .filterNot { it.archived }
                .filter { chat -> if (projectId == null) chat.quick else !chat.quick && !chat.legacy && chat.projectId?.value == projectId }
                .sortedByDescending { it.lastAt }
                .take(RECENT_LIMIT)
                .map { chat ->
                    val agent = chat.agentConfigId?.let(agents::get)
                    LauncherRecentChat(
                        id = chat.id.value,
                        title = chat.displayTitle,
                        agentName = agent?.name,
                        agentLogo = agent?.let(ChatMapping::logo),
                        status = when (ShellMapping.status(chat)) {
                            RowStatus.NeedsYou -> RecentStatus.NeedsYou
                            RowStatus.Working -> RecentStatus.Working
                            RowStatus.Failed -> RecentStatus.Failed
                            RowStatus.Idle -> RecentStatus.Done
                        },
                        time = rowTime(chat.lastAt, now).ifEmpty { null },
                    )
                }
        }

        private val ChatSummary.lastAt: Long get() = updatedAt.takeIf { it > 0L } ?: createdAt

        private fun newestChat(chats: List<ChatSummary>, agent: ComposerAgentEntry?): SessionId? =
            agent?.let { a -> chats.filter { it.agentConfigId == a.configId }.maxByOrNull { it.lastAt }?.id }

        /** The picked agent, else the first ready one, else the first listed. */
        fun selectedEntry(entries: List<ComposerAgentEntry>, key: String?): ComposerAgentEntry? =
            entries.firstOrNull { it.configId == key } ?: entries.firstOrNull { it.ready } ?: entries.firstOrNull()
    }
}
