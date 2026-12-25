package dev.usetroupe.android.feature.projects.shell

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.rememberMenuMotion
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/**
 * One row of the chat's header menu (v2 `J1`). Each row is shown only when this client can do it,
 * with the host call behind it:
 * - Rename: `rename_session` (`src-tauri/src/web/ws/dispatch.rs:102`).
 * - Open terminal here: the terminal socket's `spawn {projectId, cols, rows, cwd}`
 *   (`crates/troupe-protocol/src/terminal.rs:20`) in the chat's folder.
 * - Open files: the Files tab over the `/fs/` routes (`src-tauri/src/web/router/mod.rs:210-219`).
 * - Reload chat: closes the chat's subscription and loads it again (`ChatViewModel.reload`). It does
 *   not restart the agent. The PWA's restart (`stores/reload-chat.ts` `reloadAgentChat`) is more than
 *   `kill_agent`: it closes the chat on a process other chats share, reopens it on a new process
 *   with its MCP servers, and blocks while a reply, queue or question is open.
 * - Copy chat ID: the chat id, as the PWA's "Copy chat ID" (`rail-chat-menu.tsx:197-202`); there is
 *   no chat URL to copy.
 * - Close chat: `close_session`.
 * - Delete chat: `delete_session` (`dispatch.rs:99`), after the confirm sheet (v2 `J2`).
 *
 * Pin and Archive live in the shared `sidebar/layout` store, written with `store_write`, which this
 * client has no call for; Changes needs the Work sheet to open from outside the chat screen. All
 * three are hidden.
 */
enum class ChatMenuItem(val label: String, val icon: ImageVector, val event: ShellEvent?, val destructive: Boolean = false) {
    Rename("Rename", TroupeIcons.Edit, ShellEvent.StartRenameChat),
    OpenTerminal("Open terminal here", TroupeIcons.TerminalSquare, ShellEvent.OpenTerminalHere),
    OpenFiles("Open files", TroupeIcons.Folder, ShellEvent.OpenFiles),
    Reload("Reload chat", TroupeIcons.RefreshCw, ShellEvent.ReloadChat),
    CopyId("Copy chat ID", TroupeIcons.Copy, ShellEvent.CopyChatReference),
    Close("Close chat", TroupeIcons.X, ShellEvent.CloseChat),
    /** Its event names the chat: [ChatMenu] sends `RequestDeleteChat(chatId)`. */
    Delete("Delete chat", TroupeIcons.Trash2, event = null, destructive = true),
}

/** The menu's rows for [menu], in v2 order; Delete comes last, after a separator. */
fun chatMenuItems(menu: ShellSheet.ChatMenu): List<ChatMenuItem> = buildList {
    if (menu.canRename) add(ChatMenuItem.Rename)
    if (menu.hasProject) {
        add(ChatMenuItem.OpenTerminal)
        add(ChatMenuItem.OpenFiles)
    }
    add(ChatMenuItem.Reload)
    add(ChatMenuItem.CopyId)
    if (menu.isOpen) add(ChatMenuItem.Close)
    if (menu.canDelete) add(ChatMenuItem.Delete)
}

private val MenuShape = RoundedCornerShape(16.dp)
private val RowShape = RoundedCornerShape(10.dp)

/**
 * The chat's header menu (v2 `J1`): a 240dp `popover` card, radius 16, the xl shadow, 4dp
 * padding, under the header's "…" at the end. Rows are 44dp, 15sp, sentence case with a 17dp
 * glyph; the destructive row is last after a 0.5dp separator. A tap outside or back closes it.
 */
@Composable
fun ChatMenu(menu: ShellSheet.ChatMenu, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val motion = rememberMenuMotion(visible = true)
    LowerKeyboard()
    BackHandler { onEvent(ShellEvent.CloseSheet) }
    Box(
        Modifier
            .fillMaxSize()
            .then(with(motion) { Modifier.menuFade() })
            .pointerInput(Unit) { detectTapGestures { onEvent(ShellEvent.CloseSheet) } },
    ) {
        Column(
            Modifier
                .align(Alignment.TopEnd)
                .statusBarsPadding()
                .padding(top = 52.dp, end = 10.dp)
                .width(240.dp)
                .then(with(motion) { Modifier.menuScale(TransformOrigin(1f, 0f)) })
                .testTag("chat-menu")
                .troupeShadow(TroupeTheme.shadows.xl, MenuShape, fill = colors.popover)
                .pointerInput(Unit) { detectTapGestures { } }
                .padding(4.dp),
        ) {
            chatMenuItems(menu).forEach { item ->
                if (item.destructive) {
                    Box(Modifier.padding(horizontal = 8.dp, vertical = 4.dp).fillMaxWidth().height(0.5.dp).background(colors.border))
                }
                MenuRow(item) {
                    onEvent(item.event ?: ShellEvent.RequestDeleteChat(menu.chatId))
                }
            }
        }
    }
}

@Composable
private fun MenuRow(item: ChatMenuItem, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val ink = if (item.destructive) colors.destructive else colors.foreground
    val wash = if (item.destructive) colors.destructive.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0.06f)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(if (pressed) wash else Color.Transparent, RowShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(item.icon, contentDescription = null, tint = if (item.destructive) colors.destructive else colors.mutedForeground, modifier = Modifier.size(17.dp))
        Text(item.label, style = TroupeTheme.typography.row.copy(fontSize = 15.sp), color = ink, maxLines = 1)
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
    ) {
        Text(
            confirm.message,
            style = TroupeTheme.typography.body.copy(fontSize = 15.sp, lineHeight = 22.sp),
            color = colors.secondaryForeground,
            modifier = Modifier.padding(start = 4.dp, end = 4.dp, bottom = 8.dp),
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

/**
 * Takes focus off the composer and lowers the keyboard when the menu opens. Sheets do this
 * themselves.
 */
@Composable
private fun LowerKeyboard() {
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        focus.clearFocus()
        keyboard?.hide()
    }
}
