package dev.usetroupe.android.feature.projects.shell

/**
 * What the shell's controls report. The screen is stateless: every tap becomes one of these and a
 * caller decides what happens to the data (open the chat, switch the project, store a rename).
 * Presentation state (which overlay is open, the search text, the rename draft) is applied by
 * [ShellReducer] so the module is runnable and testable on its own.
 */
sealed interface ShellEvent {
    /** ☰, the attention pill, or TalkBack's "Open menu". */
    data object OpenDrawer : ShellEvent

    data object CloseDrawer : ShellEvent

    data object NewChat : ShellEvent

    /** The Quick chats heading's +. */
    data object NewQuickChat : ShellEvent

    data object OpenMoreSheet : ShellEvent

    /** The header title/subtitle block or the drawer's project row. */
    data object OpenProjectSwitcher : ShellEvent

    /** The drawer's host row. */
    data object OpenHostSwitcher : ShellEvent

    /** Scrim, drag, handle, system back or a chosen row. */
    data object CloseSheet : ShellEvent

    data class SetSearch(val query: String) : ShellEvent

    data class SelectChat(val chatId: String) : ShellEvent

    data class SelectProject(val projectId: String) : ShellEvent

    data class SelectHost(val hostId: String) : ShellEvent

    data class OpenChatActions(val chatId: String) : ShellEvent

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

    data object LoadMoreChats : ShellEvent

    data object OpenProjectSettings : ShellEvent

    data class SetProjectDefault(val projectId: String) : ShellEvent

    data object AddProject : ShellEvent

    data object AddHost : ShellEvent

    data object OpenRemoteAccessSettings : ShellEvent

    data object OpenSettings : ShellEvent

    data object ReportBug : ShellEvent

    /** The toast's close button, or its timer. */
    data object DismissToast : ShellEvent
}

/**
 * Applies the shell's own presentation to [state]. Data changes (the active project, the chat list,
 * a stored rename) belong to whoever owns [ShellUiState]: they receive the same event and update
 * those fields. Back is handled by each overlay's own handler, innermost first, so this reducer
 * never needs to know the overlay order.
 */
object ShellReducer {
    fun reduce(state: ShellUiState, event: ShellEvent): ShellUiState {
        val actions = state.sheet as? ShellSheet.ChatActions
        return when (event) {
            ShellEvent.OpenDrawer -> state.copy(drawerOpen = true, search = "")
            ShellEvent.CloseDrawer ->
                state.copy(drawerOpen = false, sheet = null, confirm = null, search = "")
            ShellEvent.NewChat, ShellEvent.NewQuickChat ->
                state.copy(drawerOpen = false, sheet = null, search = "")
            ShellEvent.OpenMoreSheet -> state.copy(sheet = ShellSheet.More)
            ShellEvent.OpenProjectSwitcher ->
                state.copy(drawerOpen = false, sheet = ShellSheet.Projects)
            // The picker is a popover under the drawer's host row, so it needs the drawer.
            ShellEvent.OpenHostSwitcher -> state.copy(drawerOpen = true, sheet = ShellSheet.Hosts)
            ShellEvent.CloseSheet -> state.copy(sheet = null)
            is ShellEvent.SetSearch -> state.copy(search = event.query)
            is ShellEvent.SelectChat -> state.copy(
                drawerOpen = false,
                sheet = null,
                search = "",
                announcement = state.chats.firstOrNull { it.id == event.chatId }?.titleOrFallback,
            )
            is ShellEvent.SelectProject, is ShellEvent.SelectHost ->
                state.copy(drawerOpen = false, sheet = null, search = "")
            is ShellEvent.OpenChatActions -> {
                val chat = state.chats.firstOrNull { it.id == event.chatId }
                state.copy(
                    sheet = ShellSheet.ChatActions(
                        chatId = event.chatId,
                        title = chat?.titleOrFallback ?: state.title,
                        canRename = chat?.canRename ?: true,
                        canDelete = chat?.canDelete ?: true,
                        isOpen = chat?.open ?: false,
                    ),
                )
            }
            ShellEvent.StartRenameChat -> if (actions == null) {
                state
            } else {
                state.copy(sheet = actions.copy(renaming = true, renameDraft = actions.title))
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
                val chat = state.chats.firstOrNull { it.id == event.chatId }
                state.copy(
                    sheet = null,
                    confirm = ShellConfirm(
                        chatId = event.chatId,
                        title = "Delete chat",
                        message = "Delete \u201C${chat?.titleOrFallback ?: state.title}\u201D? " +
                            "This action cannot be undone.",
                    ),
                )
            }
            ShellEvent.ConfirmDeleteChat, ShellEvent.CancelDeleteChat -> state.copy(confirm = null)
            ShellEvent.CopyChatReference -> state.copy(sheet = null)
            ShellEvent.ReloadChat -> state.copy(sheet = null)
            ShellEvent.CloseChat -> state.copy(
                drawerOpen = false,
                sheet = null,
                announcement = "Chat closed",
            )
            ShellEvent.LoadMoreChats -> state
            ShellEvent.OpenProjectSettings, ShellEvent.AddProject, ShellEvent.AddHost,
            ShellEvent.OpenRemoteAccessSettings, ShellEvent.OpenSettings, ShellEvent.ReportBug,
            -> state.copy(drawerOpen = false, sheet = null)
            is ShellEvent.SetProjectDefault -> state
            ShellEvent.DismissToast -> state.copy(toast = null)
        }
    }
}
