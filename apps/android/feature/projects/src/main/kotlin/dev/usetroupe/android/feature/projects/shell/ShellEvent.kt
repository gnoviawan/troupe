package dev.usetroupe.android.feature.projects.shell

/**
 * What the shell's controls report. The screens are stateless: every tap becomes one of these and
 * a caller decides what happens to the data (open the chat, pick the project, store a rename).
 * Presentation state (which sheet is open, the search text, the rename draft) is applied by
 * [ShellReducer] so the module is testable on its own. Tab switching and back belong to the app's
 * navigation, not to these events.
 */
sealed interface ShellEvent {
    /** A row of the projects sheet. A project also becomes the active project. */
    data class SetFilter(val filter: ChatFilter) : ShellEvent

    /** The header of [tab]: what the app shows, which project and which computer. */
    data class OpenScope(val tab: Tab = Tab.Chats) : ShellEvent

    /** A long press on a row of the projects sheet: its actions view. */
    data class OpenProjectActions(val projectId: String) : ShellEvent

    /** The Add project row: a note, since the phone cannot browse the computer's folders. */
    data object OpenAddProjectNote : ShellEvent

    /** The actions view's back, or the note's. */
    data object ProjectsBack : ShellEvent

    data class SetProjectDefault(val projectId: String) : ShellEvent

    /** The sheet's computer row. */
    data object OpenComputers : ShellEvent

    data object OpenManageComputers : ShellEvent

    data class SelectHost(val hostId: String) : ShellEvent

    data object AddHost : ShellEvent

    /** The avatar. */
    data object OpenSettings : ShellEvent

    /** The search icon. */
    data object OpenSearch : ShellEvent

    data class SetSearch(val query: String) : ShellEvent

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
        val projects = state.sheet as? ShellSheet.Projects
        return when (event) {
            is ShellEvent.SetFilter -> state.copy(filter = event.filter, sheet = null)
            is ShellEvent.OpenScope -> state.copy(sheet = ShellSheet.Projects())
            is ShellEvent.OpenProjectActions -> state.copy(sheet = ShellSheet.Projects(actionsFor = event.projectId))
            ShellEvent.OpenAddProjectNote -> state.copy(sheet = ShellSheet.Projects(addNote = true))
            ShellEvent.ProjectsBack -> if (projects == null) state else state.copy(sheet = ShellSheet.Projects())
            is ShellEvent.SetProjectDefault -> state
            ShellEvent.OpenComputers -> state.copy(sheet = ShellSheet.Computers)
            // The app opens Settings › Computers; the switch sheet closes under it.
            ShellEvent.OpenManageComputers -> state.copy(sheet = null)
            is ShellEvent.SelectHost, ShellEvent.AddHost, ShellEvent.OpenSettings -> state.copy(sheet = null)
            ShellEvent.OpenSearch -> state.copy(sheet = null, search = "")
            is ShellEvent.SetSearch -> state.copy(search = event.query)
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
            is ShellEvent.ChangeRenameDraft -> if (actions == null) {
                state
            } else {
                state.copy(sheet = actions.copy(renameDraft = event.text))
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
            is ShellEvent.StartFromStarter -> state.copy(sheet = null)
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
            hasProject = chat?.projectId != null,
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
