package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * A chat's actions (`#b-chat-actions`), from a long press on its row or the chat's ⋮. Under the
 * title, the agent and the chat's status and place say which chat this is. Rename chat (inline,
 * with Cancel and Save), Copy chat reference (the chat's id), Reload this chat (from the chat
 * itself) and Close chat (open chats), then Delete chat alone, which hands off to the confirm.
 * Pin, Mark as unread and Archive have no host method yet, so they are not shown.
 */
@Composable
fun ChatActionsSheet(
    sheet: ShellSheet.ChatActions,
    chat: HomeChat?,
    onEvent: (ShellEvent) -> Unit,
) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = if (sheet.renaming) "Rename chat" else sheet.title,
        // Rename brings the keyboard up: the sheet sits on it (the sheet pads the nav bar itself).
        modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
        bodySpacing = 10.dp,
    ) {
        if (chat != null) ChatIdentity(chat)
        if (sheet.renaming) {
            RenameField(
                value = sheet.renameDraft,
                label = "Rename ${sheet.title}",
                onValueChange = { onEvent(ShellEvent.ChangeRenameDraft(it)) },
                onDone = { if (sheet.renameDraft.isNotBlank()) onEvent(ShellEvent.CommitRenameChat) },
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TroupeButton(
                    text = "Cancel",
                    onClick = { onEvent(ShellEvent.CancelRenameChat) },
                    variant = TroupeButtonVariant.Secondary,
                    modifier = Modifier.weight(1f),
                )
                TroupeButton(
                    text = "Save",
                    onClick = { onEvent(ShellEvent.CommitRenameChat) },
                    enabled = sheet.renameDraft.isNotBlank(),
                    modifier = Modifier.weight(1f),
                )
            }
        } else {
            SheetGroup {
                if (sheet.canRename) {
                    SheetRow(title = "Rename chat", icon = TroupeIcons.Edit, onClick = { onEvent(ShellEvent.StartRenameChat) })
                }
                SheetRow(title = "Copy chat reference", icon = TroupeIcons.Copy, onClick = { onEvent(ShellEvent.CopyChatReference) })
                if (sheet.onScreen) {
                    SheetRow(title = "Reload this chat", icon = TroupeIcons.RefreshCw, onClick = { onEvent(ShellEvent.ReloadChat) })
                }
                if (sheet.isOpen) {
                    SheetRow(title = "Close chat", icon = TroupeIcons.X, onClick = { onEvent(ShellEvent.CloseChat) })
                }
            }
            if (sheet.canDelete) {
                SheetGroup {
                    DestructiveRow(label = "Delete chat", onClick = { onEvent(ShellEvent.RequestDeleteChat(sheet.chatId)) })
                }
            }
        }
    }
}

/** `.b-who`, under the sheet title: the agent's logo, then the status and where the chat lives. */
@Composable
private fun ChatIdentity(chat: HomeChat) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().padding(bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AgentGlyph(logo = chat.agentLogo, name = chat.agentName, size = 16.dp)
        chat.agentName?.let {
            Text(text = it, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            MetaDot()
        }
        when (chat.status) {
            RowStatus.Working -> TroupeSpinner(size = 13.dp, tint = colors.mutedForeground)
            RowStatus.NeedsYou -> Box(Modifier.size(6.dp).background(colors.warning, TroupeRadii.Full))
            RowStatus.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
            RowStatus.Idle -> Unit
        }
        statusWord(chat.status)?.let { word ->
            Text(
                text = word,
                style = ShellText.meta,
                color = when (chat.status) {
                    RowStatus.NeedsYou -> colors.warning
                    RowStatus.Failed -> colors.destructive
                    else -> colors.mutedForeground
                },
                maxLines = 1,
            )
            MetaDot()
        }
        Text(
            text = chat.placeLabel,
            style = ShellText.meta,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            modifier = Modifier.weight(1f, fill = false),
        )
    }
}

/** A sheet row in the destructive ink, alone in its card: a 10% destructive wash while pressed. */
@Composable
private fun DestructiveRow(label: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .background(if (pressed) colors.destructive.copy(alpha = 0.10f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(start = 14.dp, end = 10.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Trash2, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(18.dp))
        Text(text = label, style = TroupeTheme.typography.sheetRowTitle, color = colors.destructive, maxLines = 1)
    }
}

/**
 * The inline rename field: 44dp, an `input` edge, 8dp radius, 16sp text, focus on entry with the
 * caret after the title, so backspace edits it. Done commits; the caller stores the title. The
 * field owns its text while it is shown: [value] only seeds it, since the draft changes nowhere else.
 */
@Composable
private fun RenameField(
    value: String,
    label: String,
    onValueChange: (String) -> Unit,
    onDone: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.field.copy(color = colors.foreground, textAlign = TextAlign.Start)
    val focus = remember { FocusRequester() }
    var field by remember { mutableStateOf(TextFieldValue(value, TextRange(value.length))) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(colors.background, TroupeRadii.LgShape)
            .border(TroupeHairline.Regular, colors.input, TroupeRadii.LgShape)
            .padding(horizontal = 12.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        BasicTextField(
            value = field,
            onValueChange = { next ->
                val changed = next.text != field.text
                field = next
                if (changed) onValueChange(next.text)
            },
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { onDone() }),
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focus)
                .semantics { contentDescription = label },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) { inner() }
            },
        )
    }
}
