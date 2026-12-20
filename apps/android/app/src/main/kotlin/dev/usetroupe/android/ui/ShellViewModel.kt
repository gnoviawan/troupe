package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.DeleteResult
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.domain.RenameResult
import dev.usetroupe.android.core.data.domain.SetDefaultResult
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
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
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/** Navigation the shell asks for. */
sealed interface ShellNav {
    data class OpenChat(val chatId: String) : ShellNav

    /** The new-chat launcher on [projectId], or a quick chat when null. */
    data class NewChat(val projectId: String?) : ShellNav

    data object CloseChat : ShellNav

    data object ReloadChat : ShellNav

    data object AddHost : ShellNav

    data object OpenSettings : ShellNav

    data class Copy(val text: String) : ShellNav
}

private data class WorkspaceData(val projects: ProjectsState, val chats: List<ChatSummary>)

/**
 * The shell: header, drawer with the active project's chats, the project switcher and (through
 * [ShellSheet.Hosts]) the F2 host picker. Presentation (which overlay is open, search, rename
 * draft) is F1's [ShellReducer]; data comes from the active host's workspace. Switching project
 * is device-local ([dev.usetroupe.android.session.HostWorkspace.selectProject]): no frame, the
 * connection is untouched.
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
) : ViewModel() {
    private val presentation = MutableStateFlow(ShellUiState())
    private val onScreen = MutableStateFlow<String?>(null)
    private var toastSeq = 0L
    private var defaulting: String? = null

    private val _nav = MutableSharedFlow<ShellNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<ShellNav> = _nav.asSharedFlow()

    private val data: Flow<WorkspaceData?> = sessions.workspace.flatMapLatest { workspace ->
        if (workspace == null) flowOf(null) else combine(workspace.projects, workspace.chats) { p, c -> WorkspaceData(p, c) }
    }

    private val link = combine(sessions.links, sessions.activeHostId) { links, id -> id?.let { links[it] } }

    private val hostRows = combine(hosts.hosts, hosts.fleet, sessions.links, sessions.activeHostId) { saved, fleet, links, active ->
        saved.orEmpty().filter { !it.archived }.map { ShellMapping.hostRow(it, links[it.hostId], fleet, active, clock()) }
    }

    val state: StateFlow<ShellUiState> = combine(data, hostRows, presentation, onScreen, link) { data, rows, ui, chatId, link ->
        val projects = data?.projects ?: ProjectsState()
        val chats = data?.chats.orEmpty()
        val activeProject = projects.activeProjectId?.value
        val current = chats.firstOrNull { it.id.value == chatId }
        val hostEntries = rows.map(ShellMapping::hostEntry)
        ui.copy(
            title = ShellMapping.title(current),
            subtitle = ShellMapping.subtitle(projects, current),
            attentionCount = ShellMapping.attention(chats, activeProject, chatId),
            canNewChat = data != null,
            chatOnScreen = chatId != null,
            project = projects.activeProject?.let { ShellMapping.project(it, activeProject) },
            host = hostEntries.firstOrNull { it.isActive },
            projects = ShellMapping.projects(projects),
            hosts = hostEntries,
            chats = ShellMapping.chats(chats, activeProject, chatId, ShellMapping.canWrite(link)),
            moreChats = 0,
            nowMs = clock(),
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

    /** The chat on screen (or none): it groups under Active and titles the header. */
    fun setChatOnScreen(chatId: String?) {
        onScreen.value = chatId
    }

    fun onEvent(event: ShellEvent) {
        val before = state.value
        presentation.value = ShellReducer.reduce(before, event).let { next ->
            presentation.value.copy(
                drawerOpen = next.drawerOpen,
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
            is ShellEvent.SelectProject -> {
                workspace?.selectProject(ProjectId(event.projectId))
                viewModelScope.launch {
                    val place = lastPlace.load()
                    lastPlace.save(place.copy(hostId = workspace?.hostId ?: place.hostId, projectId = event.projectId, chatId = null))
                }
                if (onScreen.value != null) _nav.tryEmit(ShellNav.CloseChat)
            }
            is ShellEvent.SelectHost -> viewModelScope.launch { hosts.open(event.hostId) }
            ShellEvent.NewChat -> _nav.tryEmit(ShellNav.NewChat(before.project?.id))
            ShellEvent.NewQuickChat -> _nav.tryEmit(ShellNav.NewChat(null))
            ShellEvent.CopyChatReference -> {
                val chatId = (before.sheet as? ShellSheet.ChatActions)?.chatId ?: onScreen.value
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
            ShellEvent.AddHost -> _nav.tryEmit(ShellNav.AddHost)
            ShellEvent.OpenSettings -> _nav.tryEmit(ShellNav.OpenSettings)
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
     * quick view; the row goes when the host confirms.
     */
    private fun delete(chatId: String) {
        val workspace = sessions.workspace.value ?: return
        if (currentLink() !is LinkState.Connected) {
            toast(DELETE_FAILED, error = true)
            return
        }
        if (onScreen.value == chatId) _nav.tryEmit(ShellNav.CloseChat)
        forgetLastChat(chatId)
        viewModelScope.launch {
            if (workspace.deleteChat(SessionId(chatId)) is DeleteResult.Failed) toast(DELETE_FAILED, error = true)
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

    /**
     * The host picker closed itself. A dismiss leaves the drawer it opened from, as the PWA's
     * popover does; a pick or Add host leaves the drawer too, for the screen that follows.
     */
    fun closeHostPicker(keepDrawer: Boolean) {
        if (presentation.value.sheet != ShellSheet.Hosts) return
        presentation.value = presentation.value.copy(sheet = null, drawerOpen = keepDrawer && presentation.value.drawerOpen)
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
