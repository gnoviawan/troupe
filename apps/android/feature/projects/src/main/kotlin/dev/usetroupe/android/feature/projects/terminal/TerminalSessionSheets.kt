package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** The one sheet (or the close confirm) over the session screen. System back closes it. */
@Composable
internal fun SessionSheets(state: TerminalSessionUiState, onEvent: (TerminalSessionEvent) -> Unit) {
    val close = { onEvent(TerminalSessionEvent.CloseSheet) }
    SheetHost(state.sheet) { sheet ->
        when (sheet) {
            SessionSheet.Actions -> ActionsSheet(state, onEvent)
            is SessionSheet.Rename -> TroupeMobileSheet(
                visible = true,
                onDismissRequest = close,
                title = "Rename terminal",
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
                ButtonRow {
                    TroupeButton("Save", save, enabled = sheet.draft.isNotBlank(), size = TroupeButtonSize.Phone)
                    TroupeButton("Cancel", close, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
                }
            }
            is SessionSheet.History -> TroupeMobileSheet(
                visible = true,
                onDismissRequest = close,
                title = "Command history",
                bodyPadding = PaddingValues(0.dp),
                bodySpacing = 0.dp,
            ) {
                if (sheet.commands.isEmpty()) RowNote("No commands typed on this phone yet.")
                sheet.commands.forEach { entry ->
                    ListRow(
                        title = AnnotatedString(entry.command, SpanStyle(fontFamily = TerminalText.chipMono.fontFamily)),
                        onClick = { onEvent(TerminalSessionEvent.InsertHistory(entry.command)) },
                        weight = RowWeight.Old,
                        quiet = "${entry.terminalName} · ${entry.whenLabel}",
                    )
                }
            }
            SessionSheet.ConfirmClose -> ConfirmSheet(
                visible = true,
                onDismissRequest = close,
                question = "Close ${state.name}?",
                message = "The shell and anything running in it stop.",
                confirmLabel = TerminalLabels.CLOSE,
                onConfirm = { onEvent(TerminalSessionEvent.ConfirmClose) },
                destructive = true,
            )
        }
    }
}

private fun lines(count: Int): String = if (count == 1) "1 line" else "$count lines"

/**
 * `e-actions`: Rename, Restart (exited only) and Clear; the output actions; and Stop process and
 * Close terminal in the destructive ink. A view-only device keeps only Copy all output and Send
 * output to a chat.
 */
@Composable
private fun ActionsSheet(state: TerminalSessionUiState, onEvent: (TerminalSessionEvent) -> Unit) {
    val canWrite = !state.readOnly
    val exited = state.exited != null
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(TerminalSessionEvent.CloseSheet) },
        title = state.name,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        RowNote(listOfNotNull(state.status.label()?.word, state.detail).joinToString(" · "))
        if (canWrite) {
            SheetRow("Rename", icon = TroupeIcons.Edit) { onEvent(TerminalSessionEvent.StartRename) }
            if (exited) {
                SheetRow("Restart", subtitle = "Opens a new shell in the same folder, with the same name.", icon = TroupeIcons.RotateCcw) {
                    onEvent(TerminalSessionEvent.Restart)
                }
            }
            SheetRow("Clear", icon = TroupeIcons.CircleDashed) { onEvent(TerminalSessionEvent.Clear) }
        }
        SheetRow("Copy all output", icon = TroupeIcons.Copy, value = lines(state.totalLines)) { onEvent(TerminalSessionEvent.CopyAll) }
        SheetRow("Send output to a chat", icon = TroupeIcons.MessageSquarePlus, chevron = true) { onEvent(TerminalSessionEvent.SendToChat) }
        if (canWrite) {
            SheetRow("Command history", icon = TroupeIcons.History, chevron = true) { onEvent(TerminalSessionEvent.ShowHistory) }
            RowDivider()
            if (!exited) {
                SheetRow("Stop process", subtitle = "Sends Ctrl+C. The terminal stays open.", icon = TroupeIcons.Stop, danger = true) {
                    onEvent(TerminalSessionEvent.StopProcess)
                }
            }
            SheetRow(TerminalLabels.CLOSE, icon = TroupeIcons.X, danger = true) { onEvent(TerminalSessionEvent.CloseTerminal) }
        }
    }
}
