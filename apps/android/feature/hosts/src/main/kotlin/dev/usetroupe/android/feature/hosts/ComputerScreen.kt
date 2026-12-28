package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** One computer: its name, how this phone reaches it, its connection log, and Remove. */
@Composable
fun ComputerScreen(id: String, state: HostPickerUiState, onBack: () -> Unit, onCopyLog: () -> Unit, onEvent: (HostPickerEvent) -> Unit) {
    val row = (state.hosts + state.archived).firstOrNull { it.id == id }
    HostsPage(
        title = row?.name ?: ComputersCopy.TITLE,
        onBack = onBack,
        over = {
            SheetHost(row?.takeIf { state.renamingId == id }) { RenameSheet(state, onEvent) }
            SheetHost(state.removeTarget) { target ->
                TroupePhoneModal(
                    visible = true,
                    onDismissRequest = { onEvent(HostPickerEvent.DismissRemove) },
                    title = ComputersCopy.removeTitle(target.name),
                    message = state.removeError ?: ComputersCopy.removeMessage(target.name),
                    confirmLabel = ComputersCopy.REMOVE_SHORT,
                    dismissLabel = ComputersCopy.CANCEL,
                    destructive = true,
                    onConfirm = { onEvent(HostPickerEvent.ConfirmRemove) },
                )
            }
        },
    ) {
        if (row == null) {
            if (!state.loading) RowNote(ComputersCopy.GONE)
            return@HostsPage
        }
        state.error?.let { RowNote(it) }
        SheetRow(ComputersCopy.NAME, value = row.name, chevron = true, onClick = { onEvent(HostPickerEvent.StartRename(id)) })
        if (!row.isActive || row.status != HostStatusWord.Online) SheetRow(ComputersCopy.STATUS, subtitle = HostsLogic.computerLine(row))
        row.routeDetail?.let { SheetRow(ComputersCopy.ROUTE, value = it) }
        row.pairedLabel?.let { SheetRow(ComputersCopy.PAIRED, value = it) }
        when {
            row.archived -> SheetRow(ComputersCopy.RESTORE, onClick = { onEvent(HostPickerEvent.ToggleArchive(id)) })
            !row.isActive -> SheetRow(ComputersCopy.USE, onClick = { onEvent(HostPickerEvent.SelectHost(id)) })
        }
        SheetRow(
            ComputersCopy.COPY_LOG,
            subtitle = if (state.logCopied) ComputersCopy.COPIED else ComputersCopy.COPY_LOG_DETAIL,
            onClick = onCopyLog,
        )
        RowDivider(Modifier.padding(vertical = 6.dp))
        SheetRow(ComputersCopy.REMOVE, danger = true, onClick = { onEvent(HostPickerEvent.RequestRemove(id)) })
        RowNote(ComputersCopy.forgets(row.name))
    }
}

@Composable
private fun RenameSheet(state: HostPickerUiState, onEvent: (HostPickerEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(HostPickerEvent.CancelRename) },
        title = ComputersCopy.NAME,
        bodyPadding = PaddingValues(start = 24.dp, end = 24.dp, top = 4.dp, bottom = 16.dp),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            HostsTextField(
                value = state.renameValue,
                onValueChange = { onEvent(HostPickerEvent.RenameValueChange(it)) },
                label = ComputersCopy.NAME_FIELD,
                onSubmit = { onEvent(HostPickerEvent.SaveRename) },
            )
            state.renameError?.let { FormError(it) }
            ButtonRow {
                TroupeButton(ComputersCopy.SAVE, { onEvent(HostPickerEvent.SaveRename) }, size = TroupeButtonSize.Phone)
                TroupeButton(ComputersCopy.CANCEL, { onEvent(HostPickerEvent.CancelRename) }, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary)
            }
        }
    }
}
