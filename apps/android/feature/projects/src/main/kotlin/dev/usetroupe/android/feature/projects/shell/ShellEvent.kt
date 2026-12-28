package dev.usetroupe.android.feature.projects.shell

/**
 * What the shell's controls report. The screens are stateless: every tap becomes one of these and
 * a caller decides what happens to the data (open the chat, pick the project, store a rename).
 * Presentation state (which sheet is open, the filter, the rename draft) is applied by
 * [ShellReducer] so the module is testable on its own. Tab switching and back belong to the app's
 * navigation, not to these events.
 */
sealed interface ShellEvent {
    /** A pick in the sheet behind the header. A project also becomes the one every other tab shows. */
    data class SetFilter(val filter: ChatFilter) : ShellEvent

    /** The app goes on in this project (the composer's pick, the files of a chat); "All chats" stays all chats. */
    data class UseProject(val projectId: String) : ShellEvent

    /** The header of [tab]: what the app shows, which project and which computer. */
    data class OpenScope(val tab: Tab = Tab.Chats) : ShellEvent

    /** A long press on a project in the sheet: its actions view. */
    data class OpenProjectActions(val projectId: String) : ShellEvent

    /** One view back in the sheet. */
    data object ScopeBack : ShellEvent

    data class SetProjectDefault(val projectId: String) : ShellEvent

    data object StartRenameProject : ShellEvent

    data object CommitRenameProject : ShellEvent

    data class SetHomeView(val view: HomeView) : ShellEvent

    /** The sheet's gear: the computers in Settings. */
    data object OpenManageComputers : ShellEvent

    data class SelectHost(val hostId: String) : ShellEvent

    data object AddHost : ShellEvent

    /** The avatar. */
    data object OpenSettings : ShellEvent

    /** The search icon. */
    data object OpenSearch : ShellEvent

    data class SetSearch(val query: String) : ShellEvent

    /** Null shows every chat but the archived ones. */
    data class SetSearchFilter(val filter: SearchFilter?) : ShellEvent

    /** Scrim, drag, handle or system back on a sheet. */
    data object CloseSheet : ShellEvent

    data class SelectChat(val chatId: String) : ShellEvent

    /** A long press on a chat row. */
    data class OpenChatActions(val chatId: String) : ShellEvent

    /** The chat top bar's ⋮: the actions of the chat on screen. */
    data object OpenChatMenu : ShellEvent

    data object StartRenameChat : ShellEvent

    data class ChangeRenameDraft(val text: String) : ShellEvent

    data object CommitRenameChat : ShellEvent

    data object CancelRenameChat : ShellEvent

    data class RequestDeleteChat(val chatId: String) : ShellEvent

    data object ConfirmDeleteChat : ShellEvent

    data object CancelDeleteChat : ShellEvent

    data object CopyChatReference : ShellEvent

    data object CloseChat : ShellEvent

    data object ReloadChat : ShellEvent

    /** The chat menu's Open terminal here: a new terminal in the chat's project folder. */
    data object OpenTerminalHere : ShellEvent

    /** The chat menu's Open files: the Files tab on the chat's project. */
    data object OpenFiles : ShellEvent

    /** A first-day starter: New chat with [text] filled in, nothing sent. */
    data class StartFromStarter(val text: String) : ShellEvent

    /** Opens New chat on [projectId], or for a quick chat when null. */
    data class NewTask(val projectId: String?) : ShellEvent

    /** Reach the computer now, not at the app's next own try. */
    data object TryAgain : ShellEvent

    /** The toast's close button, or its timer. */
    data object DismissToast : ShellEvent
}

/**
 * Applies the shell's own presentation to [state]. Data changes (the active project, the chat list,
 * a stored rename) belong to whoever owns [ShellUiState]: they receive the same event and update
 * those fields. Back is handled by each sheet's own handler, innermost first.
 */
object ShellReducer {
    fun reduce(state: ShellUiState, event: ShellEvent): ShellUiState {
        val actions = state.sheet as? ShellSheet.ChatActions
        val menu = state.sheet as? ShellSheet.ChatMenu
        val scope = state.sheet as? ShellSheet.Scope
        return when (event) {
            is ShellEvent.SetFilter -> state.copy(filter = event.filter, sheet = null)
            is ShellEvent.UseProject -> if (state.filter == ChatFilter.All) state else state.copy(filter = ChatFilter.Project(event.projectId))
            is ShellEvent.OpenScope -> state.copy(sheet = ShellSheet.Scope(event.tab))
            is ShellEvent.OpenProjectActions -> if (scope == null || !state.canWrite) state else state.copy(sheet = scope.copy(actionsFor = event.projectId))
            ShellEvent.ScopeBack -> when {
                scope == null -> state
                scope.renameDraft != null -> state.copy(sheet = scope.copy(renameDraft = null))
                else -> state.copy(sheet = scope.copy(actionsFor = null))
            }
            ShellEvent.StartRenameProject -> {
                val project = state.projects.firstOrNull { it.id == scope?.actionsFor } ?: return state
                state.copy(sheet = scope?.copy(renameDraft = project.name))
            }
            is ShellEvent.SetProjectDefault -> state
            is ShellEvent.SetHomeView -> state.copy(homeView = event.view)
            ShellEvent.CommitRenameProject,
            ShellEvent.OpenManageComputers,
            is ShellEvent.SelectHost,
            ShellEvent.AddHost,
            ShellEvent.OpenSettings,
            ShellEvent.OpenSearch,
            -> state.copy(sheet = null)
            // The search page keeps its own state, so typing in it leaves the shell alone.
            is ShellEvent.SetSearch, is ShellEvent.SetSearchFilter -> state
            ShellEvent.CloseSheet -> state.copy(sheet = null)
            is ShellEvent.SelectChat -> state.copy(
                sheet = null,
                announcement = state.chats.firstOrNull { it.id == event.chatId }?.titleOrFallback,
            )
            is ShellEvent.OpenChatActions -> state.copy(sheet = chatActions(state, event.chatId, onScreen = false))
            ShellEvent.OpenChatMenu -> state.chatOnScreen?.let { state.copy(sheet = chatMenu(state, it)) } ?: state
            ShellEvent.StartRenameChat -> when {
                actions != null -> state.copy(sheet = actions.copy(renaming = true, renameDraft = actions.title))
                // The menu's Rename opens the chat's actions sheet straight on its rename field.
                menu != null -> state.copy(
                    sheet = chatActions(state, menu.chatId, onScreen = true).copy(renaming = true, renameDraft = menu.title),
                )
                else -> state
            }
            is ShellEvent.ChangeRenameDraft -> when {
                actions != null -> state.copy(sheet = actions.copy(renameDraft = event.text))
                scope?.renameDraft != null -> state.copy(sheet = scope.copy(renameDraft = event.text))
                else -> state
            }
            ShellEvent.CommitRenameChat, ShellEvent.CancelRenameChat -> if (actions == null) {
                state
            } else {
                state.copy(sheet = actions.copy(renaming = false, renameDraft = ""))
            }
            is ShellEvent.RequestDeleteChat -> {
                val copy = deleteConfirmCopy(state.host?.name)
                state.copy(
                    sheet = null,
                    confirm = ShellConfirm(chatId = event.chatId, title = copy.title, message = copy.body, confirmLabel = copy.confirm),
                )
            }
            ShellEvent.ConfirmDeleteChat, ShellEvent.CancelDeleteChat -> state.copy(confirm = null)
            ShellEvent.CopyChatReference, ShellEvent.ReloadChat, ShellEvent.OpenTerminalHere, ShellEvent.OpenFiles -> state.copy(sheet = null)
            ShellEvent.CloseChat -> state.copy(sheet = null, announcement = "Chat closed")
            is ShellEvent.StartFromStarter, is ShellEvent.NewTask -> state.copy(sheet = null)
            ShellEvent.TryAgain -> state
            ShellEvent.DismissToast -> state.copy(toast = null)
        }
    }

    private fun chatMenu(state: ShellUiState, chatId: String): ShellSheet.ChatMenu {
        val chat = state.chats.firstOrNull { it.id == chatId }
        return ShellSheet.ChatMenu(
            chatId = chatId,
            title = chat?.titleOrFallback ?: state.title,
            canRename = chat?.canRename ?: true,
            canDelete = chat?.canDelete ?: true,
            isOpen = chat?.open ?: true,
            hasProject = state.projects.any { it.id == chat?.projectId && !it.archived },
        )
    }

    private fun chatActions(state: ShellUiState, chatId: String, onScreen: Boolean): ShellSheet.ChatActions {
        val chat = state.chats.firstOrNull { it.id == chatId }
        return ShellSheet.ChatActions(
            chatId = chatId,
            title = chat?.titleOrFallback ?: state.title,
            canRename = chat?.canRename ?: true,
            canDelete = chat?.canDelete ?: true,
            isOpen = chat?.open ?: onScreen,
            onScreen = onScreen,
        )
    }
}
