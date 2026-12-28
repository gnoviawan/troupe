package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * One row of a chat's menu, shown only where it does something. Pin and Archive are written to the
 * layout every device of the computer shares. Reload loads the chat again, and does not restart its
 * agent. There is no link to a chat to copy, so Copy gives its id.
 */
enum class ChatMenuItem(val label: String, val icon: ImageVector) {
    Pin("Pin", TroupeIcons.Pin),
    Unpin("Unpin", TroupeIcons.Pin),
    Rename("Rename", TroupeIcons.Edit),
    OpenFiles("Open files", TroupeIcons.Folder),
    OpenTerminal("Open terminal here", TroupeIcons.TerminalSquare),
    Archive("Archive", TroupeIcons.Archive),
    Unarchive("Unarchive", TroupeIcons.ArchiveRestore),

    /** The rows after it take its place. */
    More("More", TroupeIcons.MoreHorizontal),
    MarkRead("Mark as read", TroupeIcons.Check),
    Reload("Reload chat", TroupeIcons.RefreshCw),
    CopyId("Copy chat ID", TroupeIcons.Copy),
    Close("Close chat", TroupeIcons.X),
    Delete("Delete chat", TroupeIcons.Trash2),
}

/** The rows of [menu] over [state], the same ones from a held row and from the chat's own dots. */
fun chatMenuItems(menu: ShellSheet.ChatMenu, state: ShellUiState): List<ChatMenuItem> {
    val chat = state.chat(menu.chatId)
    return buildList {
        // A chat that is starting is not in the list yet: nothing about it can be stored.
        if (chat != null) {
            if (state.canPlace) add(if (chat.pinned) ChatMenuItem.Unpin else ChatMenuItem.Pin)
            if (chat.canRename) add(ChatMenuItem.Rename)
            if (state.projects.any { it.id == chat.projectId && !it.archived }) {
                add(ChatMenuItem.OpenFiles)
                add(ChatMenuItem.OpenTerminal)
            }
            if (state.canPlace) add(if (chat.archived) ChatMenuItem.Unarchive else ChatMenuItem.Archive)
        }
        if (menu.more || chat == null) {
            if (chat?.unread == true && state.canWrite) add(ChatMenuItem.MarkRead)
            add(ChatMenuItem.Reload)
            add(ChatMenuItem.CopyId)
            if (menu.live && state.canWrite) add(ChatMenuItem.Close)
        } else {
            add(ChatMenuItem.More)
        }
        if (chat?.canDelete == true) add(ChatMenuItem.Delete)
    }
}

private fun ChatMenuItem.event(chatId: String): ShellEvent = when (this) {
    ChatMenuItem.Pin -> ShellEvent.SetPinned(chatId, true)
    ChatMenuItem.Unpin -> ShellEvent.SetPinned(chatId, false)
    ChatMenuItem.Rename -> ShellEvent.StartRenameChat
    ChatMenuItem.OpenFiles -> ShellEvent.OpenFiles
    ChatMenuItem.OpenTerminal -> ShellEvent.OpenTerminalHere
    ChatMenuItem.Archive -> ShellEvent.SetArchived(chatId, true)
    ChatMenuItem.Unarchive -> ShellEvent.SetArchived(chatId, false)
    ChatMenuItem.More -> ShellEvent.MoreOfChatMenu
    ChatMenuItem.MarkRead -> ShellEvent.MarkChatRead(chatId)
    ChatMenuItem.Reload -> ShellEvent.ReloadChat
    ChatMenuItem.CopyId -> ShellEvent.CopyChatReference
    ChatMenuItem.Close -> ShellEvent.CloseChat
    ChatMenuItem.Delete -> ShellEvent.RequestDeleteChat(chatId)
}

/**
 * Everything there is to do with a chat, from a held row and from the dots in the chat. Rename takes
 * the place of the rows, so when it is done no menu is left behind it.
 */
@Composable
fun ChatMenuSheet(menu: ShellSheet.ChatMenu, state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val draft = menu.renameDraft
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = if (draft != null) "Rename chat" else menu.title,
        modifier = Modifier.testTag("chat-menu"),
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        if (draft != null) RenameChat(draft, menu.title, onEvent) else Rows(menu, state, onEvent)
    }
}

@Composable
private fun Rows(menu: ShellSheet.ChatMenu, state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val chat = state.chat(menu.chatId)
    chatMenuItems(menu, state).forEach { item ->
        val ends = item == ChatMenuItem.Close || item == ChatMenuItem.Delete
        if (item == ChatMenuItem.Delete) {
            Box(
                Modifier
                    .padding(horizontal = TroupeLayout.SheetInset, vertical = 7.dp)
                    .fillMaxWidth()
                    .height(TroupeHairline.Regular)
                    .background(TroupeTheme.colors.border),
            )
        }
        SheetRow(
            title = item.label,
            icon = item.icon,
            subtitle = if (item == ChatMenuItem.Close) "Stops the agent. The chat stays" else null,
            value = chat?.projectName?.takeIf { item == ChatMenuItem.OpenFiles },
            danger = item == ChatMenuItem.Delete,
            enabled = !ends || chat?.hold == null,
            reason = chat?.hold?.words,
            onClick = { onEvent(item.event(menu.chatId)) },
        )
    }
}

@Composable
private fun RenameChat(draft: String, title: String, onEvent: (ShellEvent) -> Unit) {
    Column(Modifier.padding(horizontal = TroupeLayout.SheetInset, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RenameField(
            value = draft,
            label = "Rename $title",
            onValueChange = { onEvent(ShellEvent.ChangeRenameDraft(it)) },
            onDone = { if (draft.isNotBlank()) onEvent(ShellEvent.CommitRenameChat) },
        )
        TroupeButton(
            text = "Save",
            onClick = { onEvent(ShellEvent.CommitRenameChat) },
            enabled = draft.isNotBlank(),
            modifier = Modifier.fillMaxWidth(),
        )
        TroupeButton(
            text = "Cancel",
            onClick = { onEvent(ShellEvent.CancelRenameChat) },
            variant = TroupeButtonVariant.Secondary,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

/** What the delete confirm says (v2 `J2`); [hostName] null reads "your computer". */
@Immutable
data class DeleteConfirmCopy(val title: String, val body: String, val confirm: String)

fun deleteConfirmCopy(hostName: String?): DeleteConfirmCopy = DeleteConfirmCopy(
    title = "Delete this chat?",
    body = "The chat and its history are removed from ${hostName?.ifBlank { null } ?: "your computer"}. Files the agent changed stay.",
    confirm = "Delete chat",
)

/**
 * The delete confirm as a bottom sheet (v2 `J2`): the question, what goes and what stays, then a
 * solid destructive Delete chat over Cancel, both full width.
 */
@Composable
fun DeleteChatSheet(confirm: ShellConfirm, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CancelDeleteChat) },
        title = confirm.title,
        modifier = Modifier.testTag("delete-chat-sheet"),
        bodyPadding = PaddingValues(horizontal = TroupeLayout.SheetInset, vertical = 4.dp),
    ) {
        Text(
            confirm.message,
            style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 22.sp),
            color = colors.secondaryForeground,
            modifier = Modifier.padding(bottom = 8.dp),
        )
        TroupeButton(
            text = confirm.confirmLabel,
            onClick = { onEvent(ShellEvent.ConfirmDeleteChat) },
            variant = TroupeButtonVariant.Destructive,
            modifier = Modifier.fillMaxWidth().height(48.dp),
        )
        TroupeButton(
            text = "Cancel",
            onClick = { onEvent(ShellEvent.CancelDeleteChat) },
            variant = TroupeButtonVariant.Secondary,
            modifier = Modifier.fillMaxWidth().height(48.dp),
        )
    }
}
