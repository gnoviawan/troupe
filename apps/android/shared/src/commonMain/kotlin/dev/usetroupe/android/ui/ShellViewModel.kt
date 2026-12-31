package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.CloseResult
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.PlaceResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.design.ProjectLooks
import dev.usetroupe.android.core.design.againWithPhoneClock
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.ChatHold
import dev.usetroupe.android.feature.projects.shell.DiffStat
import dev.usetroupe.android.feature.projects.shell.HomeView
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.SearchModel
import dev.usetroupe.android.feature.projects.shell.SearchUi
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellReducer
import dev.usetroupe.android.feature.projects.shell.ShellSheet
import dev.usetroupe.android.feature.projects.shell.ShellToast
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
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
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Navigation the shell asks for. */
sealed interface ShellNav {
    data class OpenChat(val chatId: String) : ShellNav

    /** Home with its composer open in [projectId], or for a quick chat when null; [draft] fills it (a starter). */
    data class NewChat(val projectId: String?, val draft: String? = null) : ShellNav

    data object CloseChat : ShellNav

    data object ReloadChat : ShellNav

    data object AddHost : ShellNav

    data object OpenSettings : ShellNav

    /** Settings › Computers, from the gear of the sheet behind the header. */
    data object OpenComputers : ShellNav

    data object OpenSearch : ShellNav

    data class Copy(val text: String) : ShellNav

    /** The chat menu's Open terminal here: a terminal in [cwd], the chat's folder (null: its project's). */
    data class OpenTerminal(val cwd: String?) : ShellNav

    /** The chat menu's Open files: the first page of the Files tab. */
    data object OpenFiles : ShellNav

    /** The Work sheet's Open in Git: the Files tab on Changes. */
    data object OpenChanges : ShellNav
}

private data class WorkspaceData(
    val projects: ProjectsState,
    val chats: List<ChatSummary>,
    val entries: List<ComposerAgentEntry>,
    val loaded: Boolean,
    val failures: Map<SessionId, ChatTurnEnd?>,
    val hasLayout: Boolean = false,
    val holds: Map<SessionId, ChatHold> = emptyMap(),
)

/**
 * The shell: the chats and what the header picked of them, the composer's target, the sheet behind the
 * header, search and the chat actions. [HomeViewModel] lays the list out. Presentation (which sheet is
 * open, the filter, the rename draft) is [ShellReducer]'s; data comes from the active host's workspace.
 * The app has one project, so a filter on a project and the active project are always the same one.
 * Picking it is device-local ([dev.usetroupe.android.session.HostWorkspace.selectProject]):
 * no frame, the connection is untouched.
 *
 * The chat row actions and the default project go to the host. Their words are the PWA's: a refused
 * rename or delete is a toast (`lib/chat-rename.ts`, `components/chat/delete-conversation.ts`),
 * the default project a success or error toast (`ProjectSwitcherDrawer.tsx`). With no connection a
 * rename, delete or default fails at once instead of waiting out the reply budget.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ShellViewModel(
    private val sessions: SessionPort,
    private val hosts: HostsPort,
    private val lastPlace: LastPlaceStore,
    private val clock: () -> Long = ::epochMillis,
    /** The new chats on their way ([LauncherViewModel.starts]): the chat's header until the host lists it. */
    starts: StateFlow<Map<String, ChatStart>> = MutableStateFlow(emptyMap()),
) : ViewModel() {
    private val presentation = MutableStateFlow(ShellUiState())
    private val onScreen = MutableStateFlow<String?>(null)
    private val ticks = MutableStateFlow(0L)
    private var toastSeq = 0L

    /** The computer whose project from last time is picked again. */
    private val restored = MutableStateFlow<HostWorkspace?>(null)

    /**
     * The project Terminal, Files and GitHub have open, with its computer. Null until the project from
     * last time is back, so that a start is not taken for a switch.
     */
    val place: StateFlow<String?> = combine(sessions.workspace, restored) { ws, done -> ws.takeIf { it === done } }
        .flatMapLatest { ws -> ws?.projects?.map { placeOf(ws, it.activeProjectId) } ?: flowOf(null) }
        .stateIn(viewModelScope, SharingStarted.Eagerly, null)

    /** The computer that is being told its default project. */
    private var defaulting: HostWorkspace? = null

    /** The folder [branch] read last, and its answer. */
    private var lastBranch: Pair<Pair<HostWorkspace, String>, String?>? = null

    private val _nav = MutableSharedFlow<ShellNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<ShellNav> = _nav.asSharedFlow()

    /** What [HomeViewModel] learns of chats that failed: they count on the Chats tab. */
    val failures = KnownFailures()

    /** Also for [HomeViewModel]. */
    val seen = SeenComputers(lastPlace)

    private val data: Flow<WorkspaceData?> = sessions.workspace.flatMapLatest { workspace ->
        if (workspace == null) {
            flowOf(null)
        } else {
            combine(workspace.projects, workspace.chats, workspace.agentEntries, workspace.chatsLoaded, failures.turns) { p, c, e, l, f ->
                WorkspaceData(p, c, e, l, f)
            }.combine(combine(canPlaceOn(workspace), workspace.movingChats, workspace.restartingChats, ::Triple)) { all, (hasLayout, moving, restarting) ->
                all.copy(hasLayout = hasLayout, holds = ShellMapping.holds(moving.keys, restarting))
            }
        }
    }

    private fun canPlaceOn(workspace: HostWorkspace) = combine(workspace.noLayoutYet, workspace.newerLayout) { none, newer -> !none && !newer }

    private val link = combine(sessions.links, sessions.activeHostId) { links, id -> id?.let { links[it] } }

    private val headerLink: Flow<HostLink> = combine(sessions.shownLink, sessions.activeHostId, hosts.hosts.againWithPhoneClock()) { shown, id, saved ->
        shown.inHeader(saved?.firstOrNull { it.hostId == id }, clock())
    }

    /**
     * The active project's branch, asked again when the link comes back, a turn starts or ends, and
     * a tab shows. The last answer stays while the computer is away, and when the app comes back.
     */
    private val branch: Flow<String?> = sessions.workspace
        .flatMapLatest { ws ->
            ws?.projects?.map { all -> all.projects.firstOrNull { it.id == all.activeProjectId }?.path?.let { ws to it } } ?: flowOf(null)
        }
        .distinctUntilChanged()
        .flatMapLatest { target ->
            val (ws, folder) = target ?: return@flatMapLatest flowOf(null)
            combine(link.map { it is LinkState.Connected }, ws.chats.map { all -> all.count { it.busy } }, ticks, ::Triple)
                .distinctUntilChanged()
                .filter { (connected) -> connected }
                .mapLatest { ws.files.commitContext(folder) }
                .filter { it !is WorkspaceResult.Failed }
                .map { answer -> ChatViewModel.folderBranch(answer).also { lastBranch = target to it } }
                .onStart { emit(lastBranch?.takeIf { it.first == target }?.second) }
        }
        .distinctUntilChanged()

    private val hostRows = combine(hosts.hosts.againWithPhoneClock(), hosts.fleet, sessions.links, sessions.activeHostId) { saved, fleet, links, active ->
        saved.orEmpty().filter { !it.archived }.map { ShellMapping.hostRow(it, links[it.hostId], fleet, active, clock()) }
    }

    /** The chat on screen, with what the launcher knew of it while it is new. */
    private val shown = combine(onScreen, starts) { id, all -> id to id?.let { all.startOf(it) }?.chat }.distinctUntilChanged()

    private val base: Flow<ShellUiState> =
        combine(data, hostRows, presentation, shown, combine(link, headerLink, branch, ::Triple)) { data, rows, ui, (chatId, starting), (link, said, branch) ->
            val projects = data?.projects ?: ProjectsState()
            val chats = data?.chats.orEmpty()
            val entries = data?.entries.orEmpty()
            val listed = ShellMapping.chatOf(chatId, chats)
            val current = listed?.takeIf { starting == null || it.title.isNotBlank() } ?: starting
            val agent = ShellMapping.agent(current, entries)
            val hostEntries = rows.map(ShellMapping::hostEntry)
            val projectEntries = ShellMapping.projects(projects)
            val filter = ui.filter.takeIf { f ->
                f !is ChatFilter.Project || projectEntries.any { it.id == f.id && !it.archived }
            } ?: ChatFilter.All
            val homeChats = ShellMapping.homeChats(chats, projects, entries, chatId, ShellMapping.canWrite(link), data?.failures.orEmpty(), data?.holds.orEmpty())
            ui.copy(
                title = ShellMapping.title(current),
                place = ShellMapping.place(projects, current),
                agentName = agent?.name,
                agentLogo = agent?.let(ChatMapping::logo),
                attentionCount = ShellMapping.attention(homeChats),
                nextWaiting = ShellMapping.nextWaiting(homeChats),
                homeViews = HomeView.entries,
                chatOnScreen = chatId,
                project = projectEntries.firstOrNull { it.isCurrent },
                branch = branch,
                host = hostEntries.firstOrNull { it.isActive },
                link = said,
                projects = projectEntries,
                hosts = hostEntries,
                chats = homeChats,
                loaded = data?.loaded == true,
                canWrite = ShellMapping.canWrite(link),
                canPlace = ShellMapping.canWrite(link) && data?.hasLayout == true,
                filter = filter,
                composerTarget = ShellMapping.composerTarget(filter, projects),
            ).let { shown ->
                // A menu goes with its chat, when another device deletes it.
                val menu = shown.sheet as? ShellSheet.ChatMenu
                if (menu != null && shown.chat(menu.chatId) == null) shown.copy(sheet = null) else shown
            }
        }

    val state: StateFlow<ShellUiState> = combine(base, ticks, seen.all) { ui, _, known ->
        ui.copy(nowMs = clock(), mostProjects = ui.hosts.maxOfOrNull { known[it.id]?.projects ?: 0 } ?: 0)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ShellUiState())

    private val asked = MutableStateFlow(SearchUi())
    private val found = MutableStateFlow(SearchUi())

    /**
     * The search page. Apart from [state], so a letter typed here does not lay out Home again. Its
     * query and filter change with the event itself, so a page that opens never seeds its field from
     * an older search; its rows follow while it shows ([init]).
     */
    val search: StateFlow<SearchUi> = found.asStateFlow()

    /** How the projects of the shown computer look in a list. */
    val projectLooks: StateFlow<ProjectLooks> = sessions.workspace.map(::looksOf).stateIn(viewModelScope, SharingStarted.Eagerly, looksOf(sessions.workspace.value))

    private fun looksOf(workspace: HostWorkspace?): ProjectLooks = workspace?.let(::HostProjectLooks) ?: ProjectLooks.Plain

    /** The uncommitted lines of each project that has chats and some lines, by its id. The computer reads them while this is collected. */
    val projectChanges: StateFlow<Map<String, DiffStat>> = sessions.workspace.flatMapLatest { ws ->
        if (ws == null) return@flatMapLatest flowOf(emptyMap<String, DiffStat>())
        combine(ws.projects, ws.chats) { all, chats ->
            // By project has a head only for these.
            val listed = chats.mapNotNullTo(HashSet()) { chat -> chat.projectId.takeUnless { chat.archived || chat.quick || chat.legacy } }
            all.projects.filter { !it.archived && it.id in listed }.mapNotNull { p -> p.path?.let { p.id.value to it } }
        }
            .distinctUntilChanged()
            .flatMapLatest { folders ->
                if (folders.isEmpty()) return@flatMapLatest flowOf(emptyMap<String, DiffStat>())
                combine(folders.map { (id, path) -> ws.changesIn(path).map { id to it } }) { all ->
                    all.mapNotNull { (id, stat) -> stat?.takeIf { it.added + it.removed > 0 }?.let { id to DiffStat(it.added, it.removed) } }.toMap()
                }
            }
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(), emptyMap())

    init {
        viewModelScope.launch {
            found.subscriptionCount.map { it > 0 }.distinctUntilChanged().collectLatest { shows ->
                if (!shows) return@collectLatest
                combine(state.againWithPhoneClock(), asked, ::Pair).collect { (ui, ask) ->
                    if (ask == asked.value) {
                        found.value = ask.copy(rows = SearchModel.build(ui.chats, ask.query, ask.filter, ui.nowMs), loaded = ui.loaded)
                    }
                }
            }
        }
        viewModelScope.launch {
            val saved = lastPlace.homeView()
            HomeView.entries.firstOrNull { it.name == saved }?.let { view -> presentation.update { it.copy(homeView = view) } }
        }
        viewModelScope.launch { hosts.hosts.filterNotNull().collect { saved -> seen.keepOnly(saved.mapTo(HashSet()) { it.hostId }) } }
        viewModelScope.launch {
            sessions.workspace.filterNotNull().collectLatest { ws ->
                ws.projects.filter { it.loaded }.map { all -> all.projects.count { !it.archived } }
                    .collect { count -> seen.learn(ws.hostId) { it.copy(projects = count) } }
            }
        }
        // Another computer: what is open belongs to the one before.
        viewModelScope.launch {
            var shown: String? = null
            sessions.workspace.collect { workspace ->
                val hostId = workspace?.hostId ?: return@collect
                if (shown != null && shown != hostId) presentation.update { it.copy(sheet = null, confirm = null, toast = null) }
                shown = hostId
            }
        }
        // Process death: re-select the project the user last had, once per host workspace.
        viewModelScope.launch {
            sessions.workspace.collectLatest { workspace ->
                workspace ?: return@collectLatest
                val last = lastPlace.load()
                workspace.projects.first { it.loaded }
                if (last.hostId == workspace.hostId && last.projectId != null) workspace.selectProject(ProjectId(last.projectId))
                restored.value = workspace
            }
        }
    }

    /** The chat on screen (or none): it leaves the Chats count and titles the chat top bar. */
    fun setChatOnScreen(chatId: String?) {
        onScreen.value = chatId
    }

    /** Reads the branch again, and the clock for search's times. Home calls it when it shows. */
    fun tick() {
        ticks.value += 1
    }

    fun onEvent(event: ShellEvent) {
        val before = state.value
        presentation.value = ShellReducer.reduce(before, event).let { next ->
            presentation.value.copy(
                filter = next.filter,
                sheet = next.sheet,
                confirm = next.confirm,
                homeView = next.homeView,
                announcement = next.announcement,
                toast = next.toast,
            )
        }
        val menu = before.sheet as? ShellSheet.ChatMenu
        // The chat a row of the menu is about.
        val target = menu?.chatId ?: onScreen.value
        when (event) {
            is ShellEvent.OpenChatMenu -> showAgentToStop()
            // The sheet closing ends the edit as a blur does, and a blur commits.
            ShellEvent.CommitRenameChat, ShellEvent.CloseSheet -> menu?.renameDraft?.takeIf { it.isNotBlank() }?.let { rename(menu, it) }
            is ShellEvent.SetPinned -> pin(event.chatId, event.pinned)
            is ShellEvent.SetArchived -> archive(event.chatId, event.archived, before)
            is ShellEvent.UndoArchive -> if (sessions.workspace.value?.hostId == event.hostId) archive(event.chatId, false, before)
            is ShellEvent.MarkChatRead -> sessions.workspace.value?.let { ws -> viewModelScope.launch { ws.markRead(SessionId(event.chatId)) } }
            ShellEvent.ConfirmDeleteChat -> before.confirm?.chatId?.let { delete(it, before) }
            is ShellEvent.SetProjectDefault -> setDefault(event.projectId, before)
            is ShellEvent.SelectChat -> _nav.tryEmit(ShellNav.OpenChat(event.chatId))
            ShellEvent.OpenManageComputers -> _nav.tryEmit(ShellNav.OpenComputers)
            is ShellEvent.SetFilter -> (event.filter as? ChatFilter.Project)?.let { select(it.id) }
            is ShellEvent.UseProject -> select(event.projectId)
            is ShellEvent.SetHomeView -> viewModelScope.launch { lastPlace.saveHomeView(event.view.name) }
            ShellEvent.CommitRenameProject -> (before.sheet as? ShellSheet.Scope)?.let { renameProject(it, before) }
            is ShellEvent.StartFromStarter -> _nav.tryEmit(ShellNav.NewChat(before.composerTarget.projectId, event.text))
            is ShellEvent.NewTask -> _nav.tryEmit(ShellNav.NewChat(event.projectId))
            ShellEvent.CopyChatReference -> if (target != null) _nav.tryEmit(ShellNav.Copy(target))
            ShellEvent.CloseChat -> if (target != null) close(target, before)
            ShellEvent.ReloadChat -> if (target != null) reload(target, before)
            ShellEvent.OpenTerminalHere -> inProjectOfChat(target) { ShellNav.OpenTerminal(it.cwd) }
            ShellEvent.OpenFiles -> inProjectOfChat(target) { ShellNav.OpenFiles }
            ShellEvent.AddHost -> _nav.tryEmit(ShellNav.AddHost)
            ShellEvent.OpenSettings -> _nav.tryEmit(ShellNav.OpenSettings)
            ShellEvent.OpenSearch -> {
                ask { SearchUi(opening = it.opening + 1) }
                _nav.tryEmit(ShellNav.OpenSearch)
            }
            is ShellEvent.SetSearch -> ask { it.copy(query = event.query) }
            is ShellEvent.SetSearchFilter -> ask { it.copy(filter = event.filter) }
            else -> Unit
        }
    }

    /** The page first: the rows of what is asked can be there before [asked] returns, and stay. */
    private fun ask(change: (SearchUi) -> SearchUi) {
        found.update(change)
        asked.update(change)
    }

    private fun select(projectId: String) {
        val workspace = sessions.workspace.value ?: return
        workspace.selectProject(ProjectId(projectId))
        viewModelScope.launch { lastPlace.change { it.copy(hostId = workspace.hostId, projectId = projectId) } }
    }

    /** The Work sheet's Open in Git: the changes of the project of the chat on screen. */
    fun openGit() = inProjectOfChat(onScreen.value) { ShellNav.OpenChanges }

    /**
     * Goes to a tab that shows one project, once the app is in the one of [chatId]. A chat
     * without a project, or of an archived one, has no such page ([ShellMapping.projectOf]).
     */
    private fun inProjectOfChat(chatId: String?, nav: (ChatSummary) -> ShellNav) {
        val workspace = sessions.workspace.value ?: return
        val chat = ShellMapping.chatOf(chatId, workspace.chats.value) ?: return
        val project = ShellMapping.projectOf(chat, workspace.projects.value) ?: return
        val there = placeOf(workspace, project.id)
        if (place.value != there) onEvent(ShellEvent.UseProject(project.id.value))
        viewModelScope.launch {
            combine(state, place, sessions.workspace) { ui, now, ws -> ws !== workspace || (now == there && ui.project?.id == project.id.value) }.first { it }
            if (sessions.workspace.value === workspace) _nav.emit(nav(chat))
        }
    }

    /** Has the composer start chats in [projectId], null for quick ones, and returns once [state] says so. */
    suspend fun composeIn(projectId: String?) {
        val workspace = sessions.workspace.value ?: return
        if (state.value.composerTarget.projectId == projectId) return
        onEvent(ShellEvent.composeIn(projectId))
        combine(state, sessions.workspace) { ui, ws ->
            ws !== workspace || ui.composerTarget.projectId == projectId || projectId != null && ui.projects.none { it.id == projectId && it.startsChats }
        }.first { it }
    }

    private fun placeOf(workspace: HostWorkspace, project: ProjectId?): String = "${workspace.hostId}/${project?.value.orEmpty()}"

    private fun renameProject(sheet: ShellSheet.Scope, before: ShellUiState) {
        val workspace = sessions.workspace.value ?: return
        val project = before.projects.firstOrNull { it.id == sheet.actionsFor } ?: return
        val name = sheet.renameDraft?.trim().orEmpty()
        if (name.isEmpty() || name == project.name) return
        if (currentLink() !is LinkState.Connected) {
            toast(PROJECT_RENAME_FAILED, error = true)
            return
        }
        viewModelScope.launch {
            if (workspace.renameProject(ProjectId(project.id), name) is RenameProjectResult.Failed) toast(PROJECT_RENAME_FAILED, error = true, about = workspace)
        }
    }

    /**
     * `renameChat`: the title shows at once; a refusal puts the old one back with a toast. The
     * title the sheet opened with does nothing.
     */
    private fun rename(sheet: ShellSheet.ChatMenu, title: String) {
        val workspace = sessions.workspace.value ?: return
        if (title.trim() == sheet.title) return
        if (currentLink() !is LinkState.Connected) {
            toast(RENAME_FAILED, error = true)
            return
        }
        viewModelScope.launch {
            if (workspace.renameChat(SessionId(sheet.chatId), title) is RenameResult.Failed) toast(RENAME_FAILED, error = true, about = workspace)
        }
    }

    /**
     * The confirmed delete. A chat on screen leaves the screen at once, as the PWA leaves its
     * quick view; the row goes when the host confirms. A chat that switched agents deletes every
     * session in it, newest first, or the earlier ones would come back as rows
     * (`conversationDeleteIds`).
     */
    private fun delete(chatId: String, before: ShellUiState) {
        val workspace = sessions.workspace.value ?: return
        if (held(chatId, before)) return
        if (currentLink() !is LinkState.Connected) {
            toast(DELETE_FAILED, error = true)
            return
        }
        val chain = workspace.chats.value.firstOrNull { it.id.value == chatId }?.chainIds.orEmpty()
        val ids = chain.ifEmpty { listOf(SessionId(chatId)) }.asReversed()
        leave(chatId, before)
        viewModelScope.launch {
            val failed = ids.any { workspace.deleteChat(it) is DeleteResult.Failed }
            toast(if (failed) DELETE_FAILED else "Chat deleted", error = failed, about = workspace)
        }
    }

    /** Says why [chatId] cannot be closed or deleted now. The menu shows it too, but a chat can start to move while it is open. */
    private fun held(chatId: String, before: ShellUiState): Boolean {
        val hold = before.chat(chatId)?.hold ?: return false
        toast(hold.words, error = true)
        return true
    }

    /** A chat that goes takes only its own page with it, and a relaunch does not put it back on the screen. */
    private fun leave(chatId: String, before: ShellUiState) {
        if (onScreen.value == chatId || before.chat(chatId)?.open == true) _nav.tryEmit(ShellNav.CloseChat)
        val ids = sessions.workspace.value?.let { ws -> ShellMapping.chatOf(chatId, ws.chats.value)?.chainIds?.map { it.value } }.orEmpty() + chatId
        viewModelScope.launch {
            lastPlace.change { if (it.chatId in ids) it.copy(chatId = null) else it }
        }
    }

    /** Close is offered only for a chat with an agent to stop, and only the computer's agent list knows that of an idle one. */
    private fun showAgentToStop() {
        val menu = presentation.value.sheet as? ShellSheet.ChatMenu ?: return
        val live = menu.live || sessions.workspace.value?.agentFor(SessionId(menu.chatId)) != null
        presentation.update { it.copy(sheet = menu.copy(live = live)) }
    }

    private fun pin(chatId: String, pinned: Boolean) {
        val workspace = sessions.workspace.value ?: return
        val failed = if (pinned) "Could not pin the chat. Try again." else "Could not unpin the chat. Try again."
        if (currentLink() !is LinkState.Connected) {
            toast(failed, error = true)
            return
        }
        viewModelScope.launch { sayUnplaced(workspace.setPinned(SessionId(chatId), pinned), failed, workspace) }
    }

    /**
     * The row goes at once, with Undo, and comes back when the computer refuses. On a computer that has
     * no layout the answer is waited for: most likely nothing goes.
     */
    private fun archive(chatId: String, archived: Boolean, before: ShellUiState) {
        val workspace = sessions.workspace.value ?: return
        val failed = if (archived) "Could not archive the chat. Try again." else "Could not bring the chat back. Try again."
        if (currentLink() !is LinkState.Connected) {
            toast(failed, error = true)
            return
        }
        fun gone() {
            if (!archived) return
            leave(chatId, before)
            toast("Archived", error = false, about = workspace, undo = ShellEvent.UndoArchive(chatId, workspace.hostId))
        }
        val unsure = workspace.noLayoutYet.value
        if (!unsure) gone()
        viewModelScope.launch {
            val result = workspace.setArchived(SessionId(chatId), archived)
            if (result == PlaceResult.Saved) {
                if (unsure) gone()
            } else {
                sayUnplaced(result, failed, workspace)
            }
        }
    }

    private fun sayUnplaced(result: PlaceResult, failed: String, workspace: HostWorkspace) {
        val words = when (result) {
            PlaceResult.Saved -> return
            PlaceResult.NoLayoutYet -> NO_LAYOUT
            PlaceResult.NotAllowed -> "This phone can only look at this computer."
            is PlaceResult.Failed -> failed
        }
        toast(words, error = true, about = workspace)
    }

    /** Loads the chat again. From its row on Home it opens too: a chat nobody sees has nothing to load again. */
    private fun reload(chatId: String, before: ShellUiState) {
        if (onScreen.value != chatId && before.chat(chatId)?.open != true) _nav.tryEmit(ShellNav.OpenChat(chatId))
        _nav.tryEmit(ShellNav.ReloadChat)
    }

    /**
     * Close chat: the chat leaves the screen, and its agent is asked to end the session. An agent that
     * cannot end one still lets go of the chat (`closeSession` in `slices/session.ts`), so only a
     * computer that does not answer is a failure.
     */
    private fun close(chatId: String, before: ShellUiState) {
        // Nothing the computer knows of could be stopped, and a chat that is starting would go on.
        if (before.chat(chatId) == null) return
        val workspace = sessions.workspace.value ?: return
        val link = currentLink() as? LinkState.Connected
        if (link?.write == false || held(chatId, before)) return
        if (link == null) {
            toast(CLOSE_FAILED, error = true)
            return
        }
        leave(chatId, before)
        // They stay in the chat until its person sends them or takes them away.
        val kept = when (val waiting = workspace.prompt(SessionId(chatId)).value.queued.size) {
            0 -> ""
            1 -> ". Its waiting message is kept."
            else -> ". Its $waiting waiting messages are kept."
        }
        viewModelScope.launch {
            val result = workspace.closeChat(SessionId(chatId))
            val lost = result is CloseResult.Failed && result.code == null
            toast(if (lost) CLOSE_FAILED else "Chat closed$kept", error = lost, about = workspace)
        }
    }

    /** "Set as default project", one at a time (`handleSetDefault`); the label moves with the watch. */
    private fun setDefault(projectId: String, before: ShellUiState) {
        val workspace = sessions.workspace.value ?: return
        if (defaulting === workspace) return
        val name = before.projects.firstOrNull { it.id == projectId }?.name ?: projectId
        if (currentLink() !is LinkState.Connected) {
            toast("$DEFAULT_FAILED: Not connected to the computer.", error = true)
            return
        }
        defaulting = workspace
        viewModelScope.launch {
            try {
                when (val result = workspace.setDefaultProject(ProjectId(projectId))) {
                    SetDefaultResult.Set -> toast("\"$name\" is now the default project", error = false, about = workspace)
                    is SetDefaultResult.Failed ->
                        toast("$DEFAULT_FAILED: ${result.message ?: result.code ?: "unknown error"}", error = true, about = workspace)
                }
            } finally {
                if (defaulting === workspace) defaulting = null
            }
        }
    }

    private fun currentLink(): LinkState? = sessions.activeHostId.value?.let { sessions.links.value[it] }

    /** An answer [about] a computer that is no longer the shown one is not said. */
    private fun toast(message: String, error: Boolean, about: HostWorkspace? = sessions.workspace.value, undo: ShellEvent.UndoArchive? = null) {
        if (about !== sessions.workspace.value) return
        presentation.value = presentation.value.copy(toast = ShellToast(++toastSeq, message, error, undo))
    }

    companion object {
        /** `lib/chat-rename.ts`. */
        const val RENAME_FAILED: String = "Could not rename the chat. Try again."

        const val PROJECT_RENAME_FAILED: String = "Could not rename the project. Try again."

        /** `components/chat/delete-conversation.ts`. */
        const val DELETE_FAILED: String = "Could not delete that chat. Try again."

        const val CLOSE_FAILED: String = "Could not close that chat. Try again."

        /** Only a desktop makes a computer's first layout, so this phone cannot. */
        const val NO_LAYOUT: String = "Open Troupe on the computer once. Then Pin and Archive work here."

        /** `ProjectSwitcherDrawer.tsx`, followed by the reason. */
        const val DEFAULT_FAILED: String = "Could not set the default project"
    }
}
