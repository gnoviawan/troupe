package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ShellSheetBodyPadding
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * A chat row's actions (`MobileRecentsActionsSheet`, `components/mobile/MobileRecentsActionsSheet.tsx`):
 * Rename chat (project and quick chats), Copy chat reference, Close chat (open chats), and the
 * destructive Delete chat, which hands off to the delete confirm. The title is the chat's name.
 */
@Composable
fun ChatActionsSheet(
    sheet: ShellSheet.ChatActions,
    onEvent: (ShellEvent) -> Unit,
) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = sheet.title,
        bodyPadding = ShellSheetBodyPadding,
        bodySpacing = 0.dp,
    ) {
        if (sheet.renaming) {
            RenameField(
                value = sheet.renameDraft,
                label = "Rename ${sheet.title}",
                onValueChange = { onEvent(ShellEvent.ChangeRenameDraft(it)) },
                onDone = { onEvent(ShellEvent.CommitRenameChat) },
            )
        } else if (sheet.canRename) {
            ShellActionRow(
                label = "Rename chat",
                icon = TroupeIcons.Edit,
                onClick = { onEvent(ShellEvent.StartRenameChat) },
            )
        }
        ShellActionRow(
            label = "Copy chat reference",
            icon = TroupeIcons.Copy,
            onClick = { onEvent(ShellEvent.CopyChatReference) },
        )
        if (sheet.isOpen) {
            ShellActionRow(
                label = "Close chat",
                icon = TroupeIcons.X,
                onClick = { onEvent(ShellEvent.CloseChat) },
            )
        }
        if (sheet.canDelete) {
            ShellActionDivider()
            ShellActionRow(
                label = "Delete chat",
                icon = TroupeIcons.Trash2,
                destructive = true,
                onClick = { onEvent(ShellEvent.RequestDeleteChat(sheet.chatId)) },
            )
        }
    }
}

/**
 * The inline rename field (`Input`, `min-h-11 text-base` inside `px-2`): 44dp, an `input` edge,
 * 8dp radius, 16sp text, focus on entry with the caret after the title, so backspace edits it.
 * Done commits; the caller stores the title. The field owns its text while it is shown: [value]
 * only seeds it, since the draft changes nowhere else.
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
    Box(Modifier.padding(horizontal = 8.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 44.dp)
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
}
