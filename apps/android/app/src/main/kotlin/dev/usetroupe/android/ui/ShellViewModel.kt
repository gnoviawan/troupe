package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.SearchModel
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.feature.projects.shell.ShellReducer
import dev.usetroupe.android.feature.projects.shell.ShellSheet
import dev.usetroupe.android.feature.projects.shell.ShellToast
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.nav.LastPlaceStore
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

    /** Settings › Computers, from "Manage computers" in the switch sheet. */
    data object OpenComputers : ShellNav

    data object OpenSearch : ShellNav

    data class Copy(val text: String) : ShellNav

    /** The chat menu's Open terminal here: a terminal in [cwd], the chat's folder (null: its project's). */
    data class OpenTerminal(val cwd: String?) : ShellNav

    /** The chat menu's Open files: the Files tab. */
    data object OpenFiles : ShellNav
}

private data class WorkspaceData(
    val projects: ProjectsState,
    val chats: List<ChatSummary>,
    val entries: List<ComposerAgentEntry>,
    val loaded: Boolean,
    val failures: Map<SessionId, ChatTurnEnd?>,
)

/**
 * The shell: the chats and what the header picked of them, the composer's target, the projects and
 * computers sheets, search and the chat actions. [HomeViewModel] lays the list out. Presentation (which sheet is open, the filter,
 * search, the rename draft) is [ShellReducer]'s; data comes from the active host's workspace.
 * Picking a project is device-local ([dev.usetroupe.android.session.HostWorkspace.selectProject]):
 * no frame, the connection is untouched.
 *
 * The chat row actions and the host default go to the host. Their words are the PWA's: a refused
 * rename or delete is a toast (`lib/chat-rename.ts`, `components/chat/delete-conversation.ts`),
 * the host default a success or error toast (`ProjectSwitcherDrawer.tsx`). With no connection a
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
    private var defaulting: String? = null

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

    private val headerLink: Flow<HostLink> = combine(sessions.shownLink(clock), sessions.activeHostId, hosts.hosts) { shown, id, saved ->
        shown.inHeader(saved?.firstOrNull { it.hostId == id }, clock())
    }

    /**
     * The active project's branch, asked again when the link comes back, a turn starts or ends, and
     * Home shows. The last answer stays while the computer is away.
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
                .map { ChatViewModel.folderBranch(it) }
                .onStart { emit(null) }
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
            val listed = chats.firstOrNull { it.id.value == chatId } ?: chats.firstOrNull { row -> row.chainIds.any { it.value == chatId } }
            val current = listed?.takeIf { starting == null || it.title.isNotBlank() } ?: starting
            val agent = ShellMapping.agent(current, entries)
            val hostEntries = rows.map(ShellMapping::hostEntry)
            val projectEntries = ShellMapping.projects(projects, chats)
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
                chatOnScreen = chatId,
                project = projectEntries.firstOrNull { it.isCurrent },
                branch = branch,
                host = hostEntries.firstOrNull { it.isActive },
                link = said,
                projects = projectEntries,
                hosts = hostEntries,
                chats = homeChats,
                loaded = data?.loaded == true,
                filter = filter,
                composerTarget = ShellMapping.composerTarget(filter, projects),
            )
        }

    val state: StateFlow<ShellUiState> = combine(base, ticks) { ui, _ ->
        val nowMs = clock()
        ui.copy(
            nowMs = nowMs,
            searchResults = SearchModel.build(ui.chats, ui.projects, ui.search, ui.host?.name, nowMs),
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), ShellUiState())

    init {
        // Process death: re-select the project the user last had, once per host workspace.
        viewModelScope.launch {
            sessions.workspace.collect { workspace ->
                workspace ?: return@collect
                val place = lastPlace.load()
                if (place.hostId != workspace.hostId || place.projectId == null) return@collect
                workspace.projects.first { it.loaded }
                workspace.selectProject(ProjectId(place.projectId))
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
                search = next.search,
                announcement = next.announcement,
                toast = next.toast,
            )
        }
        val workspace = sessions.workspace.value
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
            // The Computers page replaced the old picker overlay: the switch sheet closes and the page opens.
            ShellEvent.OpenManageComputers -> _nav.tryEmit(ShellNav.OpenComputers)
            is ShellEvent.SetFilter -> (event.filter as? ChatFilter.Project)?.let { picked ->
                workspace?.selectProject(ProjectId(picked.id))
                viewModelScope.launch {
                    val place = lastPlace.load()
                    lastPlace.save(place.copy(hostId = workspace?.hostId ?: place.hostId, projectId = picked.id))
                }
            }
            is ShellEvent.StartFromStarter -> _nav.tryEmit(ShellNav.NewChat(before.composerTarget.projectId, event.text))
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
            ShellEvent.OpenTerminalHere -> {
                val cwd = onScreen.value?.let { id -> workspace?.chats?.value?.firstOrNull { it.id.value == id }?.cwd }
                _nav.tryEmit(ShellNav.OpenTerminal(cwd))
            }
            ShellEvent.OpenFiles -> _nav.tryEmit(ShellNav.OpenFiles)
            ShellEvent.AddHost -> _nav.tryEmit(ShellNav.AddHost)
            ShellEvent.OpenSettings -> _nav.tryEmit(ShellNav.OpenSettings)
            ShellEvent.OpenSearch -> _nav.tryEmit(ShellNav.OpenSearch)
            else -> Unit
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
            if (workspace.renameChat(SessionId(sheet.chatId), title) is RenameResult.Failed) toast(RENAME_FAILED, error = true)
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
            if (ids.any { workspace.deleteChat(it) is DeleteResult.Failed }) toast(DELETE_FAILED, error = true)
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

    /** "Set as host default", one at a time (`handleSetDefault`); the label moves with the watch. */
    private fun setDefault(projectId: String, before: ShellUiState) {
        val workspace = sessions.workspace.value ?: return
        if (defaulting != null) return
        val name = before.projects.firstOrNull { it.id == projectId }?.name ?: projectId
        if (currentLink() !is LinkState.Connected) {
            toast("$DEFAULT_FAILED: Not connected to the host.", error = true)
            return
        }
        defaulting = projectId
        viewModelScope.launch {
            try {
                when (val result = workspace.setDefaultProject(ProjectId(projectId))) {
                    SetDefaultResult.Set -> toast("\"$name\" is now the host default", error = false)
                    is SetDefaultResult.Failed ->
                        toast("$DEFAULT_FAILED: ${result.message ?: result.code ?: "unknown error"}", error = true)
                }
            } finally {
                defaulting = null
            }
        }
    }

    private fun currentLink(): LinkState? = sessions.activeHostId.value?.let { sessions.links.value[it] }

    private fun toast(message: String, error: Boolean) {
        presentation.value = presentation.value.copy(toast = ShellToast(++toastSeq, message, error))
    }

    companion object {
        /** `lib/chat-rename.ts`. */
        const val RENAME_FAILED: String = "Could not rename the chat. Try again."

        /** `components/chat/delete-conversation.ts`. */
        const val DELETE_FAILED: String = "Could not delete that chat. Try again."

        /** `ProjectSwitcherDrawer.tsx`, followed by the reason. */
        const val DEFAULT_FAILED: String = "Failed to set host default"
    }
}
