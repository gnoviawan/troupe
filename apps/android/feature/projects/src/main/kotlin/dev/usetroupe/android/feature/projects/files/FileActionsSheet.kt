package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * A file's or folder's actions, from a long press on its row. Under the name, its folder with its git
 * word or its size and age. Delete stands alone and asks first. [off] is why nothing can be changed now.
 */
@Composable
internal fun FileActionsSheet(row: FileRowUi, copied: Boolean, off: String?, onEvent: (FilesEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.Actions(null)) },
        title = row.name,
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        RowNote(listOfNotNull(row.dir.ifEmpty { "Project folder" }, row.git?.word?.label ?: row.meta.ifEmpty { null }).joinToString(" · "))
        SheetRow("Mention in chat", icon = TroupeIcons.AtSign, onClick = { onEvent(FilesEvent.Mention(row)) })
        SheetRow(
            title = "Copy path",
            icon = if (copied) TroupeIcons.Check else TroupeIcons.Copy,
            onClick = { onEvent(FilesEvent.CopyPath(row)) },
            modifier = if (copied) Modifier.semantics { stateDescription = "Copied" } else Modifier,
        )
        SheetRow("Rename", icon = TroupeIcons.Edit, enabled = off == null, reason = off, onClick = { onEvent(FilesEvent.StartRename(row)) })
        if (!row.isDirectory) {
            SheetRow("Duplicate", icon = TroupeIcons.FilePlus, enabled = off == null, reason = off, onClick = { onEvent(FilesEvent.Duplicate(row)) })
        }
        RowDivider()
        SheetRow("Delete", icon = TroupeIcons.Trash2, danger = true, enabled = off == null, reason = off, onClick = { onEvent(FilesEvent.AskDelete(row)) })
    }
}

/** The delete confirm: what goes, that it cannot come back, Delete in the destructive fill. */
@Composable
internal fun DeleteConfirm(row: FileRowUi, onEvent: (FilesEvent) -> Unit) {
    ConfirmSheet(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.AskDelete(null)) },
        question = "Delete ${row.name}?",
        confirmLabel = "Delete",
        onConfirm = { onEvent(FilesEvent.Delete(row)) },
        message = if (row.isDirectory) {
            "This deletes the folder and everything in it. This can't be undone."
        } else {
            "This can't be undone."
        },
        destructive = true,
    )
}
