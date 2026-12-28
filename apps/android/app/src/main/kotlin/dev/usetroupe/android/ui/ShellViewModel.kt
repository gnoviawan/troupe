package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameProjectResult
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.projects.shell.ChatFilter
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

    /** New chat on [projectId], or a quick chat when null; [draft] fills its composer (a starter). */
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
    private val clock: () -> Long = System::currentTimeMillis,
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

    private val data: Flow<WorkspaceData?> = sessions.workspace.flatMapLatest { workspace ->
        if (workspace == null) {
            flowOf(null)
        } else {
            combine(workspace.projects, workspace.chats, workspace.agentEntries, workspace.chatsLoaded, failures.turns) { p, c, e, l, f ->
                WorkspaceData(p, c, e, l, f)
            }
        }
    }

    private val link = combine(sessions.links, sessions.activeHostId) { links, id -> id?.let { links[it] } }

    private val headerLink: Flow<HostLink> = combine(sessions.shownLink, sessions.activeHostId, hosts.hosts) { shown, id, saved ->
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

    private val hostRows = combine(hosts.hosts, hosts.fleet, sessions.links, sessions.activeHostId) { saved, fleet, links, active ->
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
            val homeChats = ShellMapping.homeChats(chats, projects, entries, chatId, ShellMapping.canWrite(link), data?.failures.orEmpty())
            ui.copy(
                title = ShellMapping.title(current),
                place = ShellMapping.place(projects, current),
                agentName = agent?.name,
                agentLogo = agent?.let(ChatMapping::logo),
                attentionCount = ShellMapping.attention(homeChats),
                canNewChat = data != null,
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
                filter = filter,
                composerTarget = ShellMapping.composerTarget(filter, projects),
            )
        }

    val state: StateFlow<ShellUiState> = combine(base, ticks) { ui, _ ->
        ui.copy(nowMs = clock())
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ShellUiState())

    private val asked = MutableStateFlow(SearchUi())
    private val found = MutableStateFlow(SearchUi())

    /**
     * The search page. Apart from [state], so a letter typed here does not lay out Home again. Its
     * query and filter change with the event itself, so a page that opens never seeds its field from
     * an older search; its rows follow while it shows ([init]).
     */
    val search: StateFlow<SearchUi> = found.asStateFlow()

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
                combine(state, asked, ::Pair).collect { (ui, ask) ->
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
        val actions = before.sheet as? ShellSheet.ChatActions
        when (event) {
            ShellEvent.CommitRenameChat -> if (actions != null && actions.renameDraft.isNotBlank()) {
                // Enter stores a real title and closes the sheet; a blank one only ends the edit.
                presentation.value = presentation.value.copy(sheet = null)
                rename(actions, actions.renameDraft)
            }
            // The sheet closing ends the edit as a blur does, and a blur commits.
            ShellEvent.CloseSheet -> if (actions != null && actions.renaming && actions.renameDraft.isNotBlank()) {
                rename(actions, actions.renameDraft)
            }
            ShellEvent.ConfirmDeleteChat -> before.confirm?.chatId?.let(::delete)
            is ShellEvent.SetProjectDefault -> setDefault(event.projectId, before)
            is ShellEvent.SelectChat -> _nav.tryEmit(ShellNav.OpenChat(event.chatId))
            ShellEvent.OpenManageComputers -> _nav.tryEmit(ShellNav.OpenComputers)
            is ShellEvent.SetFilter -> (event.filter as? ChatFilter.Project)?.let { select(it.id) }
            is ShellEvent.UseProject -> select(event.projectId)
            is ShellEvent.SetHomeView -> viewModelScope.launch { lastPlace.saveHomeView(event.view.name) }
            ShellEvent.CommitRenameProject -> (before.sheet as? ShellSheet.Scope)?.let { renameProject(it, before) }
            is ShellEvent.StartFromStarter -> _nav.tryEmit(ShellNav.NewChat(before.composerTarget.projectId, event.text))
            is ShellEvent.NewTask -> _nav.tryEmit(ShellNav.NewChat(event.projectId))
            ShellEvent.CopyChatReference -> {
                val chatId = actions?.chatId ?: onScreen.value
                if (chatId != null) _nav.tryEmit(ShellNav.Copy(chatId))
            }
            ShellEvent.CloseChat -> {
                (actions?.chatId ?: onScreen.value)?.let { chatId ->
                    close(chatId)
                    forgetLastChat(chatId)
                }
                _nav.tryEmit(ShellNav.CloseChat)
            }
            ShellEvent.ReloadChat -> _nav.tryEmit(ShellNav.ReloadChat)
            ShellEvent.OpenTerminalHere -> inProjectOfChat { ShellNav.OpenTerminal(it.cwd) }
            ShellEvent.OpenFiles -> inProjectOfChat { ShellNav.OpenFiles }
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
        viewModelScope.launch { lastPlace.save(lastPlace.load().copy(hostId = workspace.hostId, projectId = projectId)) }
    }

    /** The Work sheet's Open in Git: the changes of the project of the chat on screen. */
    fun openGit() = inProjectOfChat { ShellNav.OpenChanges }

    /**
     * Goes to a tab that shows one project, once the app is in the one of the chat on screen. A chat
     * without a project, or of an archived one, has no such page ([ShellMapping.projectOf]).
     */
    private fun inProjectOfChat(nav: (ChatSummary) -> ShellNav) {
        val workspace = sessions.workspace.value ?: return
        val chat = ShellMapping.chatOf(onScreen.value, workspace.chats.value) ?: return
        val project = ShellMapping.projectOf(chat, workspace.projects.value) ?: return
        val there = placeOf(workspace, project.id)
        if (place.value != there) onEvent(ShellEvent.UseProject(project.id.value))
        viewModelScope.launch {
            combine(state, place, sessions.workspace) { ui, now, ws -> ws !== workspace || (now == there && ui.project?.id == project.id.value) }.first { it }
            if (sessions.workspace.value === workspace) _nav.emit(nav(chat))
        }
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
    private fun rename(sheet: ShellSheet.ChatActions, title: String) {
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
    private fun delete(chatId: String) {
        val workspace = sessions.workspace.value ?: return
        if (currentLink() !is LinkState.Connected) {
            toast(DELETE_FAILED, error = true)
            return
        }
        val chain = workspace.chats.value.firstOrNull { it.id.value == chatId }?.chainIds.orEmpty()
        val ids = chain.ifEmpty { listOf(SessionId(chatId)) }.asReversed()
        if (ids.any { it.value == onScreen.value }) _nav.tryEmit(ShellNav.CloseChat)
        ids.forEach { forgetLastChat(it.value) }
        viewModelScope.launch {
            if (ids.any { workspace.deleteChat(it) is DeleteResult.Failed }) toast(DELETE_FAILED, error = true, about = workspace)
        }
    }

    /** A closed or deleted chat is not the one a relaunch puts back on screen. */
    private fun forgetLastChat(chatId: String) {
        viewModelScope.launch {
            val place = lastPlace.load()
            if (place.chatId == chatId) lastPlace.save(place.copy(chatId = null))
        }
    }

    /**
     * Close chat: the chat leaves the screen whatever happens, and its agent is asked to end the
     * session. A refusal is only logged, in the domain (`closeSession` in `slices/session.ts`).
     */
    private fun close(chatId: String) {
        val workspace = sessions.workspace.value ?: return
        if ((currentLink() as? LinkState.Connected)?.write != true) return
        viewModelScope.launch {
            workspace.closeChat(SessionId(chatId))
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
    private fun toast(message: String, error: Boolean, about: HostWorkspace? = sessions.workspace.value) {
        if (about !== sessions.workspace.value) return
        presentation.value = presentation.value.copy(toast = ShellToast(++toastSeq, message, error))
    }

    companion object {
        /** `lib/chat-rename.ts`. */
        const val RENAME_FAILED: String = "Could not rename the chat. Try again."

        const val PROJECT_RENAME_FAILED: String = "Could not rename the project. Try again."

        /** `components/chat/delete-conversation.ts`. */
        const val DELETE_FAILED: String = "Could not delete that chat. Try again."

        /** `ProjectSwitcherDrawer.tsx`, followed by the reason. */
        const val DEFAULT_FAILED: String = "Could not set the default project"
    }
}
