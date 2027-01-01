package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.NewChatResult
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.InMemoryModelUsesStore
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.core.data.session.LaunchPicksStore
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.core.data.session.ModelUsesStore
import dev.usetroupe.android.core.data.session.last
import dev.usetroupe.android.core.data.session.settingsWith
import dev.usetroupe.android.core.data.workspace.ProjectWorktrees
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.Worktree
import dev.usetroupe.android.core.data.workspace.WorktreeApi
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.againWithPhoneClock
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.DraftStay
import dev.usetroupe.android.drafts.TargetDrafts
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.BannerAction
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.LauncherConnector
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.composer.LauncherProject
import dev.usetroupe.android.feature.chat.composer.LauncherSheet
import dev.usetroupe.android.feature.chat.composer.LauncherUiState
import dev.usetroupe.android.feature.chat.composer.LauncherWorkspace
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.feature.chat.composer.ModelSheetRoute
import dev.usetroupe.android.feature.chat.composer.PICK_LEFT
import dev.usetroupe.android.feature.chat.composer.WorkspaceMode
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.projects.shell.ShellTitles
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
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
    /** Send: show the chat that is starting ([LauncherViewModel.starts]) over Home. */
    data class Starting(val startId: String) : LauncherNav

    /** The Settings pages for agents and accounts; Back comes back here. */
    data object Agents : LauncherNav

    data object Accounts : LauncherNav

    /** A line over whatever page is there. */
    data class Say(val line: String) : LauncherNav
}

/** The projects a chat can start in. */
private val ProjectsState.startable: List<Project> get() = selectable.filter { it.canStartChats }

/** Whose agent is asked for: the composer's project, and what is known of its agent. */
private data class AgentAsk(val projectId: String?, val key: String?, val picked: Boolean)

private data class LauncherLocal(
    /** Null: a quick chat. */
    val projectId: String? = null,
    /** The computer the composer starts chats on. */
    val hostId: String? = null,
    val draft: ComposerDraft = ComposerDraft(),
    val sheet: LauncherSheet? = null,
    /** The agent of the next chat: the reader's pick ([agentPicked]), or the [defaultAgent] this project showed first. */
    val agentKey: String? = null,
    /** Picked here, also by picking its model. It goes along to a project with no pick of its own. */
    val agentPicked: Boolean = false,
    /** The model and mode picked for the next chat; a null in it follows the agent. */
    val picks: LaunchPicks? = null,
    /** What was set on each model here, by option id, for the agent and the model it was set on. */
    val set: Map<Pair<String, String>, Map<String, JsonPrimitive>> = emptyMap(),
    val place: PlacePick = PlacePick(),
    val pickerOpen: Boolean = false,
    val pickerPath: List<ModelSheetRoute> = emptyList(),
    val pickerQuery: String = "",
    val error: String? = null,
    /** Where the new chats that did not start left their messages, when that is not the composer on screen. */
    val savedIn: List<String> = emptyList(),
    /** Home without a project got the words of a project that is gone. */
    val fromGone: Boolean = false,
    /** The computer whose agents Try again reads now. */
    val readsAgentsOf: String? = null,
    val assist: AssistLocal = AssistLocal(),
    /** Another one each time the composer turns to another draft. */
    val stay: DraftStay = DraftStay(),
) {
    /** The picks made on [agentId]. A computer without that agent shows another one, which takes none of them. */
    fun picksOn(agentId: String): LaunchPicks = picks?.takeIf { it.agentId == agentId } ?: LaunchPicks(agentId)

    val field: TargetDrafts.Field get() = TargetDrafts.Field(projectId, draft, hostId)

    val ask: AgentAsk get() = AgentAsk(projectId, agentKey, agentPicked)

    /** The composer turns to another draft. What is still dictated is for this one. */
    fun left() = stay.isOf(field.key, hostId)

    /** Shows [draft], which nobody typed here just now. */
    fun showing(draft: ComposerDraft): LauncherLocal = copy(draft = draft, assist = assist.copy(untouched = true))
}

private data class LauncherData(
    val hostId: String? = null,
    val projects: ProjectsState = ProjectsState(),
    val entries: List<ComposerAgentEntry> = emptyList(),
    val chats: List<ChatSummary> = emptyList(),
    /** [entries] and [chats] are what the computer has; until then some may still come. */
    val listed: Boolean = false,
    /** The computer is there and [entries] could not be read. */
    val unread: Boolean = false,
    /** This phone may only look. */
    val viewOnly: Boolean = false,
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
    val catalog: Pair<HostWorkspace, AgentCatalog?>? = null,
    val places: Places? = null,
    val accounts: AccountsState? = null,
    /** What the folders of the projects have checked out, by path. */
    val branches: Pair<HostWorkspace, Map<String, String?>>? = null,
    val uses: List<ModelUse> = emptyList(),
)

/**
 * Home's composer: pick a project and an agent, type, Send. Nothing is created until
 * Send ([LauncherEvent.Launch]); then W2 `newChat` spawns (or reuses) the agent, creates the
 * session and sends the draft as its first prompt. Never an empty chat first: until then the chat
 * is a [ChatStart], which the chat screen shows with the message in it.
 *
 * A project chat can also run in one of the project's worktrees, or in a new one that is made on
 * Send, before the agent starts ([LaunchPlace]).
 */
@OptIn(ExperimentalCoroutinesApi::class)
class LauncherViewModel(
    private val sessions: SessionPort,
    private val clock: () -> Long = ::epochMillis,
    /** The shown computer's name, for the hero line and the strip. */
    computerName: Flow<String?> = flowOf(null),
    /** Keeps the unsent message of each project, and of none, while the app is closed. */
    private val drafts: DraftKeeper? = null,
    private val lastPicks: LaunchPicksStore = InMemoryLaunchPicksStore(),
    private val modelUses: ModelUsesStore = InMemoryModelUsesStore(),
    /** Where the list of models is made, and the chats a first message names are put into words. */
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

    /** The projects whose chats did not start, since somebody last saw it. */
    private var unstarted = emptyList<String>()
    private var toasts = 0L
    private val _toast = MutableStateFlow<ToastMessage?>(null)

    /** A chat that did not start, for every page but Home, where the composer says it. */
    val toast: StateFlow<ToastMessage?> = _toast.asStateFlow()

    fun toastGone() {
        unstarted = emptyList()
        _toast.value = null
    }

    private val _starts = MutableStateFlow<Map<String, ChatStart>>(emptyMap())

    /**
     * The new chats on their way, by [ChatStart.id]. One that failed leaves, with its draft back in
     * the launcher; one that started stays for a while ([finished]), so its screen can find its chat.
     */
    val starts: StateFlow<Map<String, ChatStart>> = _starts.asStateFlow()

    init {
        // What was picked for one computer, a yes to Bypass above all, says nothing about another.
        viewModelScope.launch {
            sessions.workspace.mapNotNull { it?.hostId }.distinctUntilChanged().collect { host ->
                val before = local.value
                // Without a project the words are for a chat on the computer they were typed for.
                val leaves = before.projectId == null && before.hostId != null && before.hostId != host
                if (leaves) {
                    targets?.leave()
                    leavePicks()
                }
                val moves = before.hostId != null && before.hostId != host
                if (moves) before.left()
                local.update { l ->
                    l.copy(hostId = host, stay = if (moves) DraftStay() else l.stay, draft = if (leaves) ComposerDraft() else l.draft, agentKey = null, agentPicked = false, picks = null, set = emptyMap(), place = PlacePick())
                        .let { if (leaves) it.copy(assist = it.assist.copy(adding = emptyList())) else it }
                        .let { if (opened) it.recalling(l.projectId) else it }
                }
            }
        }
        viewModelScope.launch {
            // Closed, on another computer, without a connection, or gone with this window: nothing more is asked then.
            combine(sessions.workspace, local.map { it.pickerOpen }.distinctUntilChanged(), sessions.links) { ws, open, links ->
                ws?.takeIf { open && links[it.hostId] is LinkState.Connected }
            }.distinctUntilChanged().collectLatest { ws ->
                if (ws == null) return@collectLatest
                ws.keepAsking(true)
                try {
                    awaitCancellation()
                } finally {
                    ws.keepAsking(false)
                }
            }
        }
        if (drafts != null) {
            viewModelScope.launch {
                combine(drafts.toHome, local.map { it.hostId.takeIf { _ -> it.projectId == null } }.distinctUntilChanged()) { homes, host -> host?.takeIf { it in homes } }
                    .filterNotNull()
                    .collect { host ->
                        drafts.toldHome(host)
                        local.update { it.copy(fromGone = true) }
                    }
            }
        }
    }

    private val data = sessions.workspace.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf(LauncherData())
        combine(ws.projects, ws.agentEntries, ws.chats, combine(ws.agentsLoaded, ws.chatsLoaded) { agents, chats -> agents && chats }) { p, e, c, listed ->
            LauncherData(ws.hostId, p, e, c, listed)
        }.combine(combine(ws.agentsUnread, sessions.links) { unread, links -> unread to links[ws.hostId] }.distinctUntilChanged()) { d, (unread, link) ->
            d.copy(unread = unread && link is LinkState.Connected, viewOnly = (link as? LinkState.Connected)?.write == false)
        }
    }

    /** The computer whose lists have settled ([LIST_SETTLED_MS]). */
    private var settled: String? = null

    init {
        // The first answer stays for as long as the composer is on this project: a chat that moves on
        // does not change the agent under the reader's eyes.
        viewModelScope.launch {
            combine(data, local.map { it.ask }.distinctUntilChanged()) { d, ask -> Triple(d.hostId, ask, agentOf(d, ask)?.takeIf { it.ready }?.configId) }
                .distinctUntilChanged()
                .collectLatest { (host, ask, answer) ->
                    if (answer == null || answer == ask.key) return@collectLatest
                    if (host != settled) delay(LIST_SETTLED_MS)
                    settled = host
                    if (sessions.workspace.value?.hostId == host) local.update { if (it.ask == ask) it.copy(agentKey = answer, agentPicked = false) else it }
                }
        }
    }

    /** What runs the next chat: the picked agent, the answer that already shows, else [defaultAgent]. */
    private fun agentOf(d: LauncherData, ask: AgentAsk): ComposerAgentEntry? {
        val host = d.hostId ?: return null
        return d.entries.firstOrNull { it.configId == ask.key }
            ?: defaultAgent(
                entries = d.entries,
                chats = d.chats,
                projectId = ask.projectId,
                kept = lastPicks.last(host, ask.projectId)?.agentId,
                lastPick = lastPicks.lastOn(host)?.agentId,
                listed = d.listed,
            )
    }

    /** Before Send there is no chat, so `@` searches the picked project and skills are the project's. */
    private val assistSource = ComposerAssistSource(
        viewModelScope,
        combine(sessions.workspace, data, local.map { it.ask }.distinctUntilChanged()) { ws, d, ask ->
            val path = ask.projectId?.let { id -> d.projects.projects.firstOrNull { it.id.value == id } }?.path
            AssistTarget(ws, searchRoot = path, skillsRoot = path, agent = agentOf(d, ask))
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
    private val lastUsed: StateFlow<LastUsed?> = combine(sessions.workspace, data, local.map { it.ask }.distinctUntilChanged()) { ws, d, ask ->
        ws to newestChat(d.chats, agentOf(d, ask))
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

    /** What this phone keeps of the picked agent's models, their settings and its modes. */
    private val catalog: Flow<Pair<HostWorkspace, AgentCatalog?>?> = combine(sessions.workspace, data, local.map { it.ask }.distinctUntilChanged()) { ws, d, ask ->
        ws to agentOf(d, ask)?.configId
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
    private val accounts: Flow<AccountsState?> = combine(sessions.workspace, data, local.map { it.ask }.distinctUntilChanged()) { ws, d, ask ->
        ws to AccountProvider.forConfig(agentOf(d, ask)?.configId)
    }.distinctUntilChanged().flatMapLatest { (ws, provider) -> provider?.let { ws?.accountsOf(it) } ?: flowOf(null) }

    /** By path, null off a repository. Read each time the list of projects opens; a path that is not in it is not read yet. */
    private val branches: Flow<Pair<HostWorkspace, Map<String, String?>>?> = combine(
        sessions.workspace,
        data.map { d -> d.projects.startable.mapNotNull { it.path } }.distinctUntilChanged(),
        local.map { it.sheet == LauncherSheet.Projects }.distinctUntilChanged(),
        ::Triple,
    ).transformLatest { (ws, paths, shown) ->
        if (ws == null || !shown) return@transformLatest
        val known = mutableMapOf<String, String?>()
        paths.chunked(BRANCHES_AT_ONCE).forEach { some ->
            coroutineScope { some.map { path -> async { path to (ws.files.commitContext(path) as? WorkspaceResult.Ok)?.value?.branch } }.awaitAll() }
                .forEach { (path, branch) -> known[path] = branch }
            emit(ws to known.toMap())
        }
    }

    private val hostFacts = combine(computerName, branch, lastUsed, catalog.onStart { emit(null) }, places.onStart { emit(null) }) { computer, branch, last, catalog, places ->
        HostFacts(computer, branch, last, catalog, places)
    }.combine(accounts) { facts, accounts -> facts.copy(accounts = accounts) }
        .combine(branches.onStart { emit(null) }) { facts, branches -> facts.copy(branches = branches) }
        .combine(modelUses.uses) { facts, uses -> facts.copy(uses = uses) }
        .againWithPhoneClock()

    private val asks = Asks()
    private val pickers = Pickers(compute)

    val state: StateFlow<LauncherUiState> = combine(data, local, sessions.workspace, assistSource.menus, hostFacts) { d, l, ws, menus, facts ->
        stateOf(d, l, ws, menus, facts)
    }.combine(asks.now) { state, asks ->
        state.copy(picker = state.picker.asking(sessions.workspace.value?.hostId, asks))
    }.combine(_starts) { state, starts ->
        state.copy(starting = starts.values.any { it.startedAs == null })
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), LauncherUiState(projectName = null, picker = ChatViewModel.emptyPicker()))

    /**
     * Sets the composer to [projectId], or a quick chat when null, with the draft that waits there
     * ([TargetDrafts]). What was picked in it follows, unless the target has its own from last time. A
     * [draft] replaces the waiting one, as a starter does.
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
            // Nor have the words that are still dictated.
            now == null -> local.value.stay.let { stay ->
                open(projectId)
                local.update { it.copy(stay = stay) }
            }
            else -> open(projectId)
        }
    }

    /**
     * Sets the composer to [projectId] with [text], which another page gives it, after what is already
     * typed there. The same text a second time adds nothing.
     */
    fun handOff(projectId: String?, text: String?) = if (text.isNullOrBlank()) {
        open(projectId)
    } else {
        target(projectId) { kept -> if (kept.text.trimEnd().endsWith(text.trimEnd())) kept else kept.backBefore(ComposerDraft(text)) }
    }

    /** Sets the composer to [projectId] with [file] picked after what is already typed there. */
    fun mention(projectId: String?, file: FileMention) = target(projectId) { it.pickAtEnd(file.token) }

    private fun target(projectId: String?, draft: (ComposerDraft) -> ComposerDraft) {
        val stays = local.value.projectId == projectId
        // Words for the composer as it is leave what was picked in it, its worktree too.
        val picked = opened && stays
        opened = true
        leavePicks()
        if (!stays) {
            targets?.leave()
            local.value.left()
        }
        local.update {
            if (picked) return@update it.copy(sheet = null, pickerOpen = false, error = null, savedIn = emptyList(), assist = AssistLocal()).showing(draft(it.draft))
            LauncherLocal(projectId = projectId, hostId = it.hostId, agentKey = it.agentKey, agentPicked = it.agentPicked, picks = it.picks, set = it.set)
                .recalling(projectId)
                .showing(draft(if (stays) it.draft else ComposerDraft()))
                .let { next -> if (stays) next.copy(stay = it.stay) else next }
        }
    }

    /** What is still being added was for the draft that goes now. */
    private fun leavePicks() {
        if (local.value.assist.adding.isNotEmpty()) _nav.tryEmit(LauncherNav.Say(PICK_LEFT))
    }

    /** What was picked last in [projectId], else the picks so far, without a yes to Bypass that was for another folder. */
    private fun LauncherLocal.recalling(projectId: String?): LauncherLocal {
        val last = sessions.workspace.value?.let { lastPicks.last(it.hostId, projectId) }
        return when {
            last != null -> copy(agentKey = null, agentPicked = false, picks = last.safe())
            agentPicked -> copy(picks = picks?.safe())
            else -> copy(agentKey = null, picks = picks?.safe())
        }
    }

    private fun LaunchPicks.safe(): LaunchPicks = withoutRisk(sessions.workspace.value?.agentEntries?.value.orEmpty())

    fun onEvent(event: LauncherEvent) {
        // The first tap took the draft; the state behind a second one can still show it.
        if (event == LauncherEvent.Launch && (local.value.draft.isBlank || local.value.assist.adding.isNotEmpty())) return
        if (event is LauncherEvent.Spoken) return onSpoken(event)
        if (((event as? LauncherEvent.Assist)?.event as? AssistEvent.Left)?.pick in local.value.assist.adding) leavePicks()
        val shown = state.value
        // Another picker takes a moment to make, and a second tap can come in it: what this composer holds is ahead of [state] then.
        val current = local.value.let { l ->
            shown.copy(
                draft = l.draft,
                sheet = l.sheet,
                picker = shown.picker.copy(sheetOpen = l.pickerOpen, path = l.pickerPath, query = l.pickerQuery),
                assist = shown.assist.copy(local = l.assist),
            )
        }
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
        // Whichever tap opened it, and on whichever of its pages.
        if (next.picker.sheetOpen && !current.picker.sheetOpen) {
            askIfUnknown()
            AccountProvider.forConfig(current.picker.agentId)?.let(::loadAccounts)
        }
        when (event) {
            is LauncherEvent.Assist -> {
                assistSource.onEvent(event.event)
                (event.event as? AssistEvent.Connectors)?.let { connectors?.onEvent(it.event) }
            }
            is LauncherEvent.PickProject -> {
                targets?.picked(event.projectId)
                local.update {
                    if (it.projectId == event.projectId) {
                        it
                    } else {
                        it.copy(projectId = event.projectId, place = PlacePick(), error = null, savedIn = emptyList(), fromGone = false).recalling(event.projectId)
                    }
                }
            }
            LauncherEvent.OpenProjects, LauncherEvent.OpenWorkspace -> placesRead.update { it + 1 }
            LauncherEvent.UseProjectFolder, is LauncherEvent.UseWorktree, LauncherEvent.UseNewWorktree -> pickPlace(next.workspace)
            is LauncherEvent.PickBase -> local.update { it.copy(place = it.place.copy(base = next.workspace?.baseBranch, createId = WorktreeApi.newCommandId(), picked = true)) }
            is LauncherEvent.NameNewWorktree -> local.update { it.copy(place = it.place.copy(typedBranch = event.text, createId = WorktreeApi.newCommandId(), picked = true)) }
            is LauncherEvent.Picker -> when (val e = event.event) {
                is ModelPickerEvent.PickAgent -> {
                    if (local.value.agentKey != e.agentId) agentTurn++
                    local.update { it.copy(agentKey = e.agentId, agentPicked = true, picks = null, error = null) }
                    askIfUnknown(justPicked = true)
                    AccountProvider.forConfig(e.agentId)?.let(::loadAccounts)
                }
                is ModelPickerEvent.SelectModel -> {
                    pick(current) { it.copy(modelId = e.modelId, effort = it.effort?.takeIf { _ -> it.modelId == e.modelId }) }
                    askIfUnknown()
                }
                is ModelPickerEvent.PickRecent -> {
                    val (agent, model, _, effort) = e.pick
                    val level = modelUses.uses.value.settingsWith(sessions.workspace.value?.hostId.orEmpty(), agent, model, effort?.name)
                    if (local.value.agentKey != agent) agentTurn++
                    local.update { it.copy(agentKey = agent, agentPicked = true, picks = it.picksOn(agent).copy(modelId = model, effort = null), set = it.set + ((agent to model) to level), error = null) }
                    askIfUnknown()
                    AccountProvider.forConfig(agent)?.let(::loadAccounts)
                }
                is ModelPickerEvent.SetOption ->
                    if (e.optionId == ChatMapping.MODE_OPTION_ID) pick(current) { it.copy(modeId = e.value) } else set(current, e.optionId, JsonPrimitive(e.value))
                is ModelPickerEvent.ToggleOption -> controlsShown(current)?.switched(e.optionId, e.checked)?.let { set(current, e.optionId, it) }
                ModelPickerEvent.OpenAgents -> _nav.tryEmit(LauncherNav.Agents)
                ModelPickerEvent.OpenAccounts -> _nav.tryEmit(LauncherNav.Accounts)
                is ModelPickerEvent.ListAction -> if (e.label == OPEN_AGENTS) onEvent(LauncherEvent.Picker(ModelPickerEvent.OpenAgents)) else askIfUnknown()
                ModelPickerEvent.AskSettings -> askIfUnknown()
                else -> Unit
            }
            LauncherEvent.Launch -> if (current.canLaunch) {
                when (val composed = current.draft.prompt(current.assist.skills)) {
                    ComposeResult.Empty -> Unit
                    is ComposeResult.MissingSkill -> local.update { it.copy(error = composed.message) }
                    is ComposeResult.Ready -> launch(composed.prompt, current, restore = current.draft)
                }
            }
            // A chat that did not start left its message in the field, so that is what Try again sends.
            is LauncherEvent.BannerActionTapped -> when {
                event.action == BannerAction.OpenAgents -> _nav.tryEmit(LauncherNav.Agents)
                local.value.error != null && current.canLaunch -> onEvent(LauncherEvent.Launch)
                else -> sessions.workspace.value?.let { ws -> if (ws.agentsUnread.value) readAgents(ws) else viewModelScope.launch { ws.refresh() } }
            }
            else -> Unit
        }
    }

    /** The field takes the words at its cursor while it still has the draft they were spoken for, else that draft does on the disk, at its end. */
    private fun onSpoken(event: LauncherEvent.Spoken) {
        val stay = event.stay as? DraftStay
        val key = stay?.key
        if (stay == null || key == null || stay === local.value.stay) {
            local.update { it.showing(it.draft.insertDictation(event.words)) }
        } else {
            drafts?.spoken(key, event.words, stay.host)
        }
    }

    private fun readAgents(ws: HostWorkspace) {
        if (local.value.readsAgentsOf == ws.hostId) return
        local.update { it.copy(readsAgentsOf = ws.hostId) }
        viewModelScope.launch {
            try {
                ws.refreshAgents()
            } finally {
                local.update { if (it.readsAgentsOf == ws.hostId) it.copy(readsAgentsOf = null) else it }
            }
        }
    }

    private fun loadAccounts(provider: AccountProvider) {
        val ws = sessions.workspace.value ?: return
        viewModelScope.launch { ws.loadAccounts(provider) }
    }

    private fun pick(shown: LauncherUiState, change: (LaunchPicks) -> LaunchPicks) =
        shown.picker.agentId.let { agent ->
            local.update { it.copy(agentKey = agent, agentPicked = true, picks = change(it.picksOn(agent))) }
        }

    /** [value] is for the model that is picked now, and for no other. */
    private fun set(shown: LauncherUiState, optionId: String, value: JsonPrimitive) {
        val picked = local.value.picks?.takeIf { it.agentId == shown.picker.agentId }?.modelId
        val model = (shown.picker.models as? ModelListState.Loaded)?.run { models.firstOrNull { it.id == picked }?.id ?: currentModelId } ?: return
        val key = shown.picker.agentId to model
        pick(shown) { it }
        local.update { it.copy(set = it.set + (key to it.set[key].orEmpty() + (optionId to value))) }
    }

    /** What the agent of [shown] said, as [shown] has it. */
    private fun controlsShown(shown: LauncherUiState): SessionControls? = sessions.workspace.value?.let { ws ->
        ws.agentEntries.value.firstOrNull { it.configId == shown.picker.agentId }?.let { controlsNow(ws, it, local.value) }
    }

    private fun pickPlace(shown: LauncherWorkspace?) {
        val place = when (shown?.mode) {
            null -> return
            WorkspaceMode.Current -> LaunchPlace.Folder
            WorkspaceMode.New -> LaunchPlace.New
            WorkspaceMode.Existing -> shown.worktree?.let { LaunchPlace.Existing(Worktree(it.name, it.branch, it.path)) } ?: return
        }
        local.update { it.copy(place = it.place.copy(place = place, picked = true), error = null) }
    }

    /** Goes up with each other agent that is picked: one that is picked again has to stay for its own moment. */
    private var agentTurn = 0

    /**
     * Has the picked agent say what it offers, and what the picked model can be set to, when the phone does
     * not know or has not heard it for a while ([STALE_MS]). What it knows shows meanwhile. It starts the
     * agent, so only a pick or a look at the models does it. It needs a project's folder, and a phone that
     * may start agents. An agent that was [justPicked] starts only when it stays picked for a moment
     * ([PICK_SETTLES_MS]) and the sheet it was picked on is still open: who taps through the agents does not start them all.
     */
    private fun askIfUnknown(justPicked: Boolean = false) {
        val ws = sessions.workspace.value ?: return
        val entry = agentOf(dataOf(ws), local.value.ask)?.takeIf { it.ready } ?: return
        val project = local.value.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }?.takeIf { it.path != null } ?: return
        if (!canChange(ws)) return
        val modelPicked = local.value.picksOn(entry.configId).modelId
        val turn = agentTurn
        val onSheet = local.value.pickerOpen
        fun stillPicked() = local.value.let {
            agentOf(dataOf(ws), it.ask)?.configId == entry.configId && it.projectId == project.id.value && it.picksOn(entry.configId).modelId == modelPicked
        }
        viewModelScope.launch {
            val key = asks.soon(ws.hostId, entry.configId) {
                // What the phone keeps may still be on its way.
                ws.loadCatalog(entry.configId)
                // Its last chat has nothing to add for an agent without models, and the computer would have to read it.
                if (ws.agentCatalogs.value[entry.configId]?.let { it.controls.modelChoices.isEmpty() && it.isFresh(null) } == true) return@soon null
                val chat = newestChat(ws.chats.value, entry)
                val ran = lastUsed.value?.takeIf { it.host === ws && it.chatId == chat }?.controls ?: chat?.let { ws.storedControls(it) }
                val catalog = ws.agentCatalogs.value[entry.configId]
                val model = controlsOf(ws.hostId, ran, catalog, entry, local.value, modelUses.uses.value).currentModelId
                // Something else can be picked and asked by now, and this question would end that one.
                if (!stillPicked() || catalog?.isFresh(model) == true) null else AskKey(ws.hostId, entry.configId, model)
            } ?: return@launch
            val answer = asks.ask(key) { isCurrent ->
                var seen = turn
                while (justPicked) {
                    delay(PICK_SETTLES_MS)
                    if (!stillPicked() || onSheet && !local.value.pickerOpen) return@ask null
                    if (seen == agentTurn) break
                    // Picked again meanwhile. That tap asked nothing when this question was on its way, so this one waits for it.
                    if (!isCurrent()) return@ask null
                    seen = agentTurn
                }
                if (stillPicked()) ws.askAgent(project, entry, key.modelId) else null
            }
            // Now that the models are here, the one picked for the last chat can be another than the agent starts on.
            if (key.modelId == null && (answer as? AskResult.Offered)?.controls?.currentModelId != null) askIfUnknown()
        }
    }

    private fun AgentCatalog.isFresh(model: String?): Boolean = settingsOf(model)?.let { clock() - it.at < STALE_MS } == true

    private fun dataOf(ws: HostWorkspace) =
        LauncherData(ws.hostId, ws.projects.value, ws.agentEntries.value, ws.chats.value, ws.agentsLoaded.value && ws.chatsLoaded.value)

    private fun canChange(ws: HostWorkspace): Boolean = (sessions.links.value[ws.hostId] as? LinkState.Connected)?.write == true

    /**
     * Starts the chat on exactly what the pill shows ([shown]). The chat shows at once, with
     * [prompt] in it; [restore] comes back to its project when it does not start.
     */
    private fun launch(prompt: OutgoingPrompt, shown: LauncherUiState, restore: ComposerDraft) {
        val ws = sessions.workspace.value ?: return
        val l = local.value
        val entry = ws.agentEntries.value.firstOrNull { it.configId == shown.picker.agentId } ?: return
        val project = l.projectId?.let { id -> ws.projects.value.projects.firstOrNull { it.id.value == id } }
        val picker = shown.picker
        // One of the recent picks can go out before its agent said what it has.
        val modelId = (picker.models as? ModelListState.Loaded)?.currentModelId ?: l.picksOn(entry.configId).modelId
        val modeId = picker.mode?.value?.takeIf { it.isNotEmpty() }
        val controls = controlsNow(ws, entry, l)
        val picks = l.picksOn(entry.configId)
        // Nobody knows what the model can be set to, or the agent lists none.
        val unknown = controls.settingsUnknown || controls.currentModelId == null
        val lastUse = modelId?.let { modelUses.uses.value.last(ws.hostId, entry.configId, it) }
        val settings = if (modelId != null && unknown) {
            remembered(lastUse, entry.configId, modelId, l).toList()
        } else {
            settingsShown(picker, controls)
        }
        val stage = PendingSend.Stage.Starting(TranscriptAgent(entry.name, ChatMapping.logo(entry)))
        val start = ChatStart.of(prompt.pending(PendingSend.newTurn(), restore, stage), project, entry, controls, ws.hostId, clock())
            .let { it.copy(chat = it.chat.copy(worktreeBranch = l.place.place.branchIn(shown.workspace))) }
        // A level that an older app saved cannot be sent while nobody knows the option it is of. It waits for the next chat.
        val waiting = picks.effort?.takeIf { unknown && controls.thoughtLevelOption == null && lastUse.withOldLevel(picks) == null }
        // From here on the message is the start's, until the computer has a chat for it.
        drafts?.keep(start.sentKey, restore)
        // The choices leave with the chat: the next one needs its own yes to Bypass and its own worktree.
        local.update { it.copy(draft = ComposerDraft(), agentKey = entry.configId, agentPicked = false, picks = it.picks?.safe(), place = PlacePick(), error = null, savedIn = emptyList(), fromGone = false) }
        _starts.update { it + (start.id to start) }
        _nav.tryEmit(LauncherNav.Starting(start.id))
        viewModelScope.launch {
            // Home takes a message while the computer is away. It goes out when the computer is back.
            sessions.links.first { it[ws.hostId] is LinkState.Connected }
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
                settings,
                start.send.turnId,
                cwd = worktree?.path,
                modeId = modeId,
                modePicked = modeId != null && modeId == picks.modeId,
                onCreated = { chat -> drafts?.outbox?.started(ws, start.sentKey, chat, start.send.turnId.value, restore) },
            )
            when (result) {
                is NewChatResult.Started -> {
                    _starts.update { it.finished(placed.copy(startedAs = result.chatId, refused = result.refused)) }
                    connectors?.started(ws, entry.name, result.connectors)
                    // Not what was shown at the tap: an agent can refuse a level. But when no answer came, the reader still likes that one.
                    val runsOn = result.runsOn?.takeIf { it.currentModelId != null && result.refused?.byAgent != false } ?: controls
                    val use = runsOn.use(ws.hostId, entry.configId, ws.agentCatalogs.value[entry.configId])
                    // While a level waits, the one this chat got is the agent's own and nobody's choice.
                    val ran = use?.let { mapOf(it.modelId to if (waiting == null) it.settings else it.settings - it.effortId.orEmpty()) }.orEmpty()
                    if (use != null) {
                        result.refused?.let { modelUses.drop(it, ws.hostId, entry.configId, use.modelId) }
                        modelUses.used(use)
                        // It is remembered now, and a later chat can change what it is.
                        val key = entry.configId to use.modelId
                        local.update {
                            if (it.hostId != ws.hostId) return@update it
                            val here = it.projectId == l.projectId && it.picks?.agentId == entry.configId
                            it.copy(
                                set = if (it.set[key] == l.set[key]) it.set - key else it.set,
                                // The reader can have gone on to another model, which this start says nothing of.
                                picks = if (here) it.picks?.let { now -> now.copy(settings = now.settings + ran, effort = if (now.modelId == picks.modelId) waiting else now.effort) } else it.picks,
                            )
                        }
                    }
                    // Another chat of this project can have started since the tap.
                    val latest = lastPicks.last(ws.hostId, l.projectId)?.takeIf { it.agentId == entry.configId }?.settings.orEmpty()
                    lastPicks.save(ws.hostId, l.projectId, picks.copy(settings = picks.settings + latest + ran, effort = waiting).withoutRisk(listOf(entry)))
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
        val projects = sessions.workspace.value?.takeIf { here }?.projects?.value
        val gone = chosen.projectId != null && projects?.live == true && projects.projects.none { it.id.value == chosen.projectId }
        // Nobody can open the composer of a project that is gone.
        val projectId = chosen.projectId.takeUnless { gone }
        val savedIn = projectName?.takeUnless { gone } ?: ShellTitles.QUICK_CHAT
        val open = local.value.projectId == projectId && (projectId != null || local.value.hostId == start.hostId)
        if (drafts == null || open) {
            local.update {
                val folder = here && !gone && it.projectId == chosen.projectId && !it.place.picked
                it.showing(back.backBefore(it.draft)).copy(
                    error = reason.takeIf { here && !gone },
                    savedIn = if (here) it.savedIn else it.savedIn + savedIn,
                    fromGone = it.fromGone || gone,
                    place = if (folder) chosen.place else it.place,
                    picks = if (folder && it.draft.isBlank && it.picks == chosen.picks?.safe()) chosen.picks else it.picks,
                )
            }
        } else {
            drafts.giveBack(DraftKey.of(projectId, start.hostId), back, start.hostId)
            local.update { it.copy(error = null, savedIn = it.savedIn + savedIn) }
        }
        if (open) local.value.let { drafts?.keep(it.field.key, it.draft, start.hostId) }
        // Its words are a draft on the disk now.
        drafts?.keep(start.sentKey, ComposerDraft())
        _starts.update { it - start.id }
        unstarted += savedIn
        _toast.value = ToastMessage(++toasts, LauncherBanner.savedIn(unstarted).title, error = true)
    }

    /** What a new chat on [entry] runs with; [ran] is what the agent's newest chat has. */
    private fun controlsOf(hostId: String?, ran: SessionControls?, catalog: AgentCatalog?, entry: ComposerAgentEntry?, l: LauncherLocal, uses: List<ModelUse>): SessionControls {
        val agent = entry?.configId.orEmpty()
        return launchControls(
            entry?.templateId,
            ran,
            catalog,
            l.picksOn(agent),
            ranWith = { model -> uses.last(hostId.orEmpty(), agent, model)?.settings.orEmpty() },
            chosen = { model -> l.chosen(agent, model) },
        )
    }

    /** What was set on [model] here, and for the rest what it had in this project. */
    private fun LauncherLocal.chosen(agent: String, model: String): Map<String, JsonPrimitive> =
        picksOn(agent).settings[model].orEmpty() + set[agent to model].orEmpty()

    /** What [model] is to be set to while nobody knows what it offers. [use] is its last one. */
    private fun remembered(use: ModelUse?, agent: String, model: String, l: LauncherLocal): Map<String, JsonPrimitive> =
        use?.settings.orEmpty() + listOfNotNull(use.withOldLevel(l.picksOn(agent))) + l.chosen(agent, model)

    /** The level an older app saved, with the option it is of; null when this use of the model does not name that one. */
    private fun ModelUse?.withOldLevel(picks: LaunchPicks): Pair<String, JsonPrimitive>? =
        this?.effortId?.let { id -> picks.oldLevelOf(modelId)?.let { level -> id to level } }

    /** Until the newest chat's own controls arrive, this can be an older chat's: null then. */
    private fun LastUsed.of(chats: List<ChatSummary>, entry: ComposerAgentEntry?): SessionControls? = controls.takeIf { chatId == newestChat(chats, entry) }

    private fun controlsNow(ws: HostWorkspace, entry: ComposerAgentEntry, l: LauncherLocal): SessionControls =
        controlsOf(ws.hostId, lastUsed.value?.takeIf { it.host === ws }?.of(ws.chats.value, entry), ws.agentCatalogs.value[entry.configId], entry, l, modelUses.uses.value)

    private suspend fun stateOf(d: LauncherData, l: LauncherLocal, ws: HostWorkspace?, menus: AssistMenus, facts: HostFacts): LauncherUiState {
        val connected = ws != null
        val projects = d.projects
        val entries = d.entries
        val entry = agentOf(d, l.ask)
        val project = l.projectId?.let { id -> projects.projects.firstOrNull { it.id.value == id } }
        val catalog = facts.catalog?.takeIf { it.first === ws }?.second
        val controls = controlsOf(d.hostId, facts.last?.takeIf { it.host === ws }?.of(d.chats, entry), catalog, entry, l, facts.uses)
        val source = PickerSource(
            agentKey = entry?.configId.orEmpty(),
            agentName = entry?.name ?: "Agent",
            controls = controls,
            entries = entries,
            catalog = catalog,
            hostId = d.hostId,
            uses = facts.uses,
            recentOf = entries.filter { it.ready }.mapTo(HashSet()) { it.configId },
            canAsk = project?.path != null && !d.viewOnly,
        )
        val picker = pickers.of(source).let { known ->
            known.copy(
                enabled = connected,
                emptyChat = true,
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
            ?: LauncherBanner.FromGone.takeIf { l.fromGone && l.projectId == null }
            ?: l.savedIn.takeIf { it.isNotEmpty() }?.let { LauncherBanner.savedIn(it) }
            ?: LauncherBanner.agentsUnread(facts.computer, reading = l.readsAgentsOf == d.hostId).takeIf { entry == null && d.unread }
            ?: ChatMapping.banner(entry)
        return LauncherUiState(
            projectName = project?.name,
            picker = picker,
            draft = l.draft,
            stay = l.stay,
            enabled = connected,
            agentReady = entry?.ready == true,
            banner = banner,
            workspace = facts.places
                ?.takeIf { it.host === ws && it.path == project?.path }
                ?.let { places -> places.found?.let { workspaceOf(it, l.place, d.chats, places.canChange) } },
            projects = projects.startable.map { project ->
                val read = facts.branches?.takeIf { (from) -> from === ws }?.second.orEmpty()
                LauncherProject(project.id.value, project.name, branch = read[project.path], hasFolder = project.path != null)
            },
            projectId = project?.id?.value,
            sheet = l.sheet,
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
        /** The chat list says it loaded a moment before it has the chats, or while it is still the one this phone kept. */
        private const val LIST_SETTLED_MS = 1_000L

        /** After this what an agent said is asked again, as on the desktop (`MODEL_CATALOG_STALE_MS`). */
        internal const val STALE_MS = 5 * 60_000L

        internal const val PICK_SETTLES_MS = 300L

        /** How many folders are asked for their branch at once. */
        private const val BRANCHES_AT_ONCE = 6
    }
}
