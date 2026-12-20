package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import kotlinx.coroutines.delay

/** After Copy the tick shows, then the sheet closes (`SHEET_COPY_TICK_MS`, `MessageActions.tsx:248`). */
internal const val SHEET_COPY_TICK_MS = 400L

/** One row of the actions sheet. */
internal enum class SheetAction { Copy, SelectText, SaveToNotes, Edit, Retry }

/** The rows for [row], in order (`MessageActions.tsx:415-495`). */
internal fun sheetActions(row: TranscriptRow, notesEnabled: Boolean, editEnabled: Boolean = true): List<SheetAction> = buildList {
    add(SheetAction.Copy)
    add(SheetAction.SelectText)
    when (row) {
        is TranscriptRow.User -> {
            if (notesEnabled && row.text.isNotBlank()) add(SheetAction.SaveToNotes)
            if (editEnabled && row.text.isNotBlank()) add(SheetAction.Edit)
        }
        is TranscriptRow.Assistant -> {
            if (notesEnabled && row.markdown.isNotBlank()) add(SheetAction.SaveToNotes)
            if (row.retryOffered) add(SheetAction.Retry)
        }
        else -> Unit
    }
}

/**
 * The long-press sheet (`MessageActionsContextMenu` on the phone): titled "Message" for a user
 * message and "Reply" for an agent reply, one grouped card of rows. System back closes it.
 */
@Composable
internal fun MessageActionsSheet(
    row: TranscriptRow?,
    notesEnabled: Boolean,
    editEnabled: Boolean,
    onDismiss: () -> Unit,
    onSelectText: (TranscriptRow) -> Unit,
    onEvent: (TranscriptEvent) -> Unit,
) {
    // Keep the last row while the sheet animates out.
    val last = remember { LastRow() }
    if (row != null) last.row = row
    val target = last.row
    var copied by remember(target) { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(SHEET_COPY_TICK_MS)
            onDismiss()
        }
    }
    TroupeMobileSheet(
        visible = row != null,
        onDismissRequest = onDismiss,
        title = if (target is TranscriptRow.User) "Message" else "Reply",
    ) {
        if (target == null) return@TroupeMobileSheet
        SheetGroup {
            sheetActions(target, notesEnabled, editEnabled).forEach { action ->
                when (action) {
                    SheetAction.Copy -> SheetRow(
                        title = if (copied) "Copied" else "Copy",
                        leading = {
                            Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
                                Icon(
                                    if (copied) TroupeIcons.Check else TroupeIcons.Copy,
                                    contentDescription = null,
                                    tint = if (copied) TroupeTheme.colors.success else TroupeTheme.colors.mutedForeground,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        },
                        onClick = {
                            if (!copied) {
                                onEvent(TranscriptEvent.Copy(copyTextOf(target)))
                                copied = true
                            }
                        },
                    )
                    SheetAction.SelectText -> SheetRow(title = "Select text", icon = TroupeIcons.Type, onClick = {
                        onDismiss()
                        onSelectText(target)
                    })
                    SheetAction.SaveToNotes -> SheetRow(title = "Save to Notes", icon = TroupeIcons.Note, onClick = {
                        onDismiss()
                        messageIdOf(target)?.let { onEvent(TranscriptEvent.SaveToNotes(it, copyTextOf(target))) }
                    })
                    SheetAction.Edit -> SheetRow(title = "Edit", icon = TroupeIcons.Edit, onClick = {
                        onDismiss()
                        if (target is TranscriptRow.User) onEvent(TranscriptEvent.Edit(target.messageId, target.editText))
                    })
                    SheetAction.Retry -> SheetRow(title = "Retry", icon = TroupeIcons.RotateCcw, onClick = {
                        onDismiss()
                        messageIdOf(target)?.let { onEvent(TranscriptEvent.Retry(it)) }
                    })
                }
            }
        }
    }
}

internal fun copyTextOf(row: TranscriptRow): String = when (row) {
    is TranscriptRow.User -> row.copyText
    is TranscriptRow.Assistant -> row.turnText
    else -> ""
}

internal fun messageIdOf(row: TranscriptRow): String? = when (row) {
    is TranscriptRow.User -> row.messageId
    is TranscriptRow.Assistant -> row.messageId
    else -> null
}

/** The row the sheet last showed; plain memory so the exit animation keeps its content. */
private class LastRow {
    var row: TranscriptRow? = null
}
