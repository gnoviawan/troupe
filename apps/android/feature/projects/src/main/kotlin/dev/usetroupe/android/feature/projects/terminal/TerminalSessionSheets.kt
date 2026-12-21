package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.SheetNote
import dev.usetroupe.android.feature.projects.shell.shellCard

/** The one sheet (or the close confirm) over the session screen. System back closes it. */
@Composable
internal fun SessionSheets(state: TerminalSessionUiState, onEvent: (TerminalSessionEvent) -> Unit) {
    val close = { onEvent(TerminalSessionEvent.CloseSheet) }
    when (val sheet = state.sheet) {
        null -> Unit
        SessionSheet.Actions -> ActionsSheet(state, onEvent)
        is SessionSheet.Rename -> TroupeMobileSheet(
            visible = true,
            onDismissRequest = close,
            title = "Rename terminal",
            // The field brings the keyboard up: the sheet sits on it (the sheet pads the nav bar itself).
            modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
            bodySpacing = 10.dp,
        ) {
            val save: () -> Unit = { if (sheet.draft.isNotBlank()) onEvent(TerminalSessionEvent.RenameSave) }
            TerminalTextField(
                value = sheet.draft,
                onValueChange = { onEvent(TerminalSessionEvent.RenameDraft(it)) },
                label = "Terminal name",
                onDone = save,
                autoFocus = true,
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TroupeButton(text = "Cancel", onClick = close, variant = TroupeButtonVariant.Secondary, modifier = Modifier.weight(1f))
                TroupeButton(text = "Save", onClick = save, enabled = sheet.draft.isNotBlank(), modifier = Modifier.weight(1f))
            }
        }
        is SessionSheet.History -> TroupeMobileSheet(
            visible = true,
            onDismissRequest = close,
            title = "Command history",
            bodySpacing = 10.dp,
        ) {
            if (sheet.commands.isEmpty()) {
                SheetNote("No commands typed on this phone yet")
            } else {
                SheetGroup {
                    sheet.commands.forEach { entry ->
                        HistoryRow(entry, onClick = { onEvent(TerminalSessionEvent.InsertHistory(entry.command)) })
                    }
                }
            }
        }
        SessionSheet.ConfirmClose -> TroupePhoneModal(
            visible = true,
            onDismissRequest = close,
            title = "Close ${state.name}?",
            message = "The shell and anything running in it stop.",
            confirmLabel = TerminalLabels.CLOSE,
            onConfirm = { onEvent(TerminalSessionEvent.ConfirmClose) },
            destructive = true,
        )
    }
}

private fun lines(count: Int): String = if (count == 1) "1 line" else "$count lines"

/**
 * `e-actions`: which terminal this is, then Rename, Restart (exited only) and Clear; the output
 * actions; and Stop process and Close terminal in the destructive ink. A view-only device keeps
 * only Copy all output and Send output to a chat.
 */
@Composable
private fun ActionsSheet(state: TerminalSessionUiState, onEvent: (TerminalSessionEvent) -> Unit) {
    val canWrite = !state.readOnly
    val exited = state.exited != null
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(TerminalSessionEvent.CloseSheet) },
        title = state.name,
        bodySpacing = 10.dp,
    ) {
        TerminalIdentity(state)
        if (canWrite) {
            SheetGroup {
                ActionRow("Rename", TroupeIcons.Edit, { onEvent(TerminalSessionEvent.StartRename) })
                if (exited) {
                    ActionRow(
                        title = "Restart",
                        icon = TroupeIcons.RotateCcw,
                        onClick = { onEvent(TerminalSessionEvent.Restart) },
                        subtitle = "Opens a new shell in the same folder, with the same name.",
                    )
                }
                ActionRow("Clear", TroupeIcons.CircleDashed, { onEvent(TerminalSessionEvent.Clear) })
            }
        }
        SheetGroup {
            ActionRow("Copy all output", TroupeIcons.Copy, { onEvent(TerminalSessionEvent.CopyAll) }, value = lines(state.totalLines))
            ActionRow("Send output to a chat", TroupeIcons.MessageSquarePlus, { onEvent(TerminalSessionEvent.SendToChat) }, chevron = true)
            if (canWrite) {
                ActionRow("Command history", TroupeIcons.History, { onEvent(TerminalSessionEvent.ShowHistory) }, chevron = true)
            }
        }
        if (canWrite) {
            SheetGroup {
                if (!exited) {
                    ActionRow(
                        title = "Stop process",
                        icon = TroupeIcons.Stop,
                        onClick = { onEvent(TerminalSessionEvent.StopProcess) },
                        subtitle = "Sends Ctrl+C. The terminal stays open.",
                        destructive = true,
                    )
                }
                ActionRow(TerminalLabels.CLOSE, TroupeIcons.X, { onEvent(TerminalSessionEvent.CloseTerminal) }, destructive = true)
            }
        }
    }
}

/** `.e-who` under the title: the terminal tile, its status and what it runs where. */
@Composable
private fun TerminalIdentity(state: TerminalSessionUiState) {
    val colors = TroupeTheme.colors
    val label = state.status.label()
    Row(
        Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(36.dp).shellCard(RoundedCornerShape(10.dp), colors.secondary),
            contentAlignment = Alignment.Center,
        ) {
            Icon(TroupeIcons.TerminalSquare, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        }
        Row(
            Modifier.weight(1f),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (label != null) {
                StatusWord(label)
                SubtitleDot()
            }
            Text(
                text = state.detail,
                style = ShellText.meta,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * `.e-act`: an 18dp icon, a title with an optional wrapping subtitle, and an optional trailing
 * value or chevron. Destructive rows take the destructive ink and a 10% destructive wash on press.
 */
@Composable
private fun ActionRow(
    title: String,
    icon: ImageVector,
    onClick: () -> Unit,
    subtitle: String? = null,
    value: String? = null,
    chevron: Boolean = false,
    destructive: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val ink = if (destructive) colors.destructive else colors.foreground
    Row(
        Modifier
            .fillMaxWidth()
            .background(if (pressed) ink.copy(alpha = 0.10f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 52.dp)
            .padding(start = 14.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = if (destructive) colors.destructive else colors.secondaryForeground, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f)) {
            Text(text = title, style = TroupeTheme.typography.sheetRowTitle, color = ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) {
                Text(text = subtitle, style = ShellText.meta, color = colors.mutedForeground, modifier = Modifier.padding(top = 2.dp))
            }
        }
        if (value != null) {
            Text(text = value, style = TroupeTheme.typography.sheetRowTitle, color = colors.mutedForeground, maxLines = 1)
        }
        if (chevron) {
            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
    }
}

/** A command typed on this phone: the command in mono, then which terminal and when. Tap types it. */
@Composable
private fun HistoryRow(entry: HistoryCommandUi, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Column(
        Modifier
            .fillMaxWidth()
            .background(if (pressed) colors.foreground.copy(alpha = 0.10f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 9.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(text = entry.command, style = TerminalText.chipMono, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(
            text = "${entry.terminalName} · ${entry.whenLabel}",
            style = ShellText.meta,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 2.dp),
        )
    }
}
