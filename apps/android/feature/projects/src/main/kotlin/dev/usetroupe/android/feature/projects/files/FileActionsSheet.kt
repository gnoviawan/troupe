package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.MetaDot
import dev.usetroupe.android.feature.projects.shell.ShellText

/**
 * A file's or folder's actions (mockup `f-file-actions`), from a long press on its row. Under the
 * name, its folder and git word say which entry this is. Rename and Duplicate (files only), Mention
 * in chat and Copy path, then Delete alone, which hands off to the confirm. A read-only computer
 * keeps Mention and Copy path.
 */
@Composable
internal fun FileActionsSheet(row: FileRowUi, copied: Boolean, readOnly: Boolean, onEvent: (FilesEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.Actions(null)) },
        title = row.name,
        bodySpacing = 10.dp,
    ) {
        FileIdentity(row)
        SheetGroup {
            SheetRow(
                title = "Rename",
                icon = TroupeIcons.Edit,
                enabled = !readOnly,
                onClick = { onEvent(FilesEvent.StartRename(row)) },
            )
            if (!row.isDirectory) {
                SheetRow(
                    title = "Duplicate",
                    icon = TroupeIcons.FilePlus,
                    enabled = !readOnly,
                    onClick = { onEvent(FilesEvent.Duplicate(row)) },
                )
            }
        }
        SheetGroup {
            SheetRow(
                title = "Mention in chat",
                icon = TroupeIcons.AtSign,
                onClick = { onEvent(FilesEvent.Mention(row.path)) },
            )
            SheetRow(
                title = "Copy path",
                icon = if (copied) TroupeIcons.Check else TroupeIcons.Copy,
                value = row.path,
                onClick = { onEvent(FilesEvent.CopyPath(row)) },
                modifier = if (copied) Modifier.semantics { stateDescription = "Copied" } else Modifier,
            )
        }
        SheetGroup {
            DestructiveRow(label = "Delete", enabled = !readOnly, onClick = { onEvent(FilesEvent.AskDelete(row)) })
        }
    }
}

/** Under the sheet title: the entry's folder, then its git word or its size and age. */
@Composable
private fun FileIdentity(row: FileRowUi) {
    val colors = TroupeTheme.colors
    val git = row.git
    Row(
        Modifier.fillMaxWidth().padding(bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = row.dir.ifEmpty { "Project root" },
            style = ShellText.meta,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        when {
            git != null -> {
                MetaDot()
                Text(text = git.word.label, style = ShellText.meta, color = git.word.ink(colors), maxLines = 1)
            }
            row.meta.isNotEmpty() -> {
                MetaDot()
                Text(text = row.meta, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

/** A sheet row in the destructive ink, alone in its card: a 10% destructive wash while pressed. */
@Composable
private fun DestructiveRow(label: String, enabled: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .background(if (pressed && enabled) colors.destructive.copy(alpha = 0.10f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(start = 14.dp, end = 10.dp, top = 8.dp, bottom = 8.dp)
            .alpha(if (enabled) 1f else 0.5f),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Trash2, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(18.dp))
        Text(text = label, style = TroupeTheme.typography.sheetRowTitle, color = colors.destructive, maxLines = 1)
    }
}

/** The delete confirm: what goes, that it cannot come back, Delete in the destructive fill. */
@Composable
internal fun DeleteConfirm(row: FileRowUi, onEvent: (FilesEvent) -> Unit) {
    TroupePhoneModal(
        visible = true,
        onDismissRequest = { onEvent(FilesEvent.AskDelete(null)) },
        title = "Delete ${row.name}?",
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
