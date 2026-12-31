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

    /** A long press on a chat row, or the dots in the chat on screen when [chatId] is null. */
    data class OpenChatMenu(val chatId: String? = null) : ShellEvent

    /** The menu's More: the rarer rows in its place. */
    data object MoreOfChatMenu : ShellEvent

    data class SetPinned(val chatId: String, val pinned: Boolean) : ShellEvent

    /** The menu's Archive and Unarchive, and a row swiped away. */
    data class SetArchived(val chatId: String, val archived: Boolean) : ShellEvent

    /** The toast's Undo; it does nothing once another computer than [hostId] shows. */
    data class UndoArchive(val chatId: String, val hostId: String) : ShellEvent

    data class MarkChatRead(val chatId: String) : ShellEvent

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

    /** A first-day starter: the composer opens with [text] in it, nothing sent. */
    data class StartFromStarter(val text: String) : ShellEvent

    /** Opens the composer in [projectId], or for a quick chat when null. */
    data class NewTask(val projectId: String?) : ShellEvent

    /** Reach the computer now, not at the app's next own try. */
    data object TryAgain : ShellEvent

    /** The toast's close button, or its timer. */
    data object DismissToast : ShellEvent

    companion object {
        /** The app goes on where the composer is set to: a project, or quick chats when null. */
        fun composeIn(projectId: String?): ShellEvent = projectId?.let(::UseProject) ?: SetFilter(ChatFilter.Quick)
    }
}

/**
 * Applies the shell's own presentation to [state]. Data changes (the active project, the chat list,
 * a stored rename) belong to whoever owns [ShellUiState]: they receive the same event and update
 * those fields. Back is handled by each sheet's own handler, innermost first.
 */
object ShellReducer {
    fun reduce(state: ShellUiState, event: ShellEvent): ShellUiState {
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
            is ShellEvent.OpenChatMenu -> (if (event.chatId == null) state.listedOnScreen else state.chat(event.chatId))?.let { state.copy(sheet = chatMenu(it)) } ?: state
            ShellEvent.MoreOfChatMenu -> if (menu == null) state else state.copy(sheet = menu.copy(more = true))
            ShellEvent.StartRenameChat -> if (menu == null) state else state.copy(sheet = menu.copy(renameDraft = menu.title))
            is ShellEvent.ChangeRenameDraft -> when {
                menu?.renameDraft != null -> state.copy(sheet = menu.copy(renameDraft = event.text))
                scope?.renameDraft != null -> state.copy(sheet = scope.copy(renameDraft = event.text))
                else -> state
            }
            ShellEvent.CommitRenameChat, ShellEvent.CancelRenameChat,
            is ShellEvent.SetPinned, is ShellEvent.MarkChatRead,
            -> state.copy(sheet = null)
            // They come from a row that left and from the notice too, when something else can be open by then.
            is ShellEvent.SetArchived -> state.withoutMenuOf(event.chatId)
            is ShellEvent.UndoArchive -> state.withoutMenuOf(event.chatId)
            is ShellEvent.RequestDeleteChat -> {
                val name = state.chat(event.chatId)?.title?.ifBlank { null }
                val computer = state.host?.name?.ifBlank { null } ?: "your computer"
                state.copy(
                    sheet = null,
                    confirm = ShellConfirm(
                        chatId = event.chatId,
                        title = "Delete ${name?.let { "“$it”" } ?: "this chat"}?",
                        message = "The chat and its history are removed from $computer. Files the agent changed stay.",
                    ),
                )
            }
            ShellEvent.ConfirmDeleteChat, ShellEvent.CancelDeleteChat -> state.copy(confirm = null)
            ShellEvent.CopyChatReference, ShellEvent.ReloadChat, ShellEvent.OpenTerminalHere, ShellEvent.OpenFiles,
            ShellEvent.CloseChat,
            -> state.copy(sheet = null)
            is ShellEvent.StartFromStarter, is ShellEvent.NewTask -> state.copy(sheet = null)
            ShellEvent.TryAgain -> state
            ShellEvent.DismissToast -> state.copy(toast = null)
        }
    }

    private fun ShellUiState.withoutMenuOf(chatId: String): ShellUiState =
        if ((sheet as? ShellSheet.ChatMenu)?.chatId == chatId) copy(sheet = null) else this

    private fun chatMenu(chat: HomeChat) = ShellSheet.ChatMenu(
        chatId = chat.id,
        title = chat.titleOrFallback,
        live = chat.open || chat.status == RowStatus.Working || chat.status == RowStatus.NeedsYou,
    )
}
