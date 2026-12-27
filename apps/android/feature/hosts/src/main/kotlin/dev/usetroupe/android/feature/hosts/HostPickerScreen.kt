package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow

/**
 * The computer picker (`components/HostSwitcher.tsx`) as a phone bottom sheet.
 *
 * Deliberate Android deviation, listed in the unit report: the PWA anchors a 320px Radix popover
 * inside the drawer; the design spec's own gap list recommends rebuilding it as a bottom sheet in
 * Compose. Rows, status vocabulary, lock, tags, archived group, add-host and settings rows and the
 * remove confirmation keep the PWA's content and order.
 *
 * @param overlay true when the sheet opens over the workspace: only the sheet's own scrim
 *   (`overlay` at 80%, `ui/sheet.tsx:22-25`) covers the shell, and a tap on it closes the
 *   sheet. False for the no-hosts route, where nothing sits beneath and the screen background
 *   fills in.
 */
@Composable
fun HostPickerScreen(state: HostPickerUiState, overlay: Boolean = false, onEvent: (HostPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val backdrop = if (overlay) Modifier.fillMaxSize() else Modifier.fillMaxSize().background(colors.background)
    Box(backdrop) {
        TroupeMobileSheet(
            visible = true,
            onDismissRequest = { onEvent(HostPickerEvent.Close) },
            title = HostsCopy.PICKER_TITLE,
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.End,
                ) {
                    if (state.loading) {
                        TroupeSpinner(size = 12.dp)
                        Spacer(Modifier.width(6.dp))
                    }
                    if (state.activeLabel != null) {
                        Text(
                            text = state.activeLabel,
                            style = TroupeTheme.typography.caption,
                            color = colors.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                if (state.error != null) {
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .clip(TroupeRadii.MdShape)
                            .background(colors.destructive.copy(alpha = 0.1f))
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                    ) {
                        Text(state.error, style = TroupeTheme.typography.caption, color = colors.destructive)
                    }
                }

                if (state.hosts.isNotEmpty()) {
                    PickerGroup {
                        state.hosts.forEachIndexed { index, row ->
                            PickerRow(
                                row = row,
                                first = index == 0,
                                renaming = state.renamingId == row.id,
                                renameValue = state.renameValue,
                                renameError = state.renameError,
                                onEvent = onEvent,
                            )
                        }
                    }
                }

                if (state.offline != null) {
                    val offline = state.offline
                    Box(Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 8.dp)) {
                        OfflineHostChatsSection(
                            state = offline,
                            onEvent = { onEvent(HostPickerEvent.Offline(it)) },
                        )
                    }
                }

                if (state.archived.isNotEmpty()) {
                    Column(
                        Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            text = HostsCopy.ARCHIVED_GROUP,
                            style = TroupeTheme.typography.sheetRowSubtitle.copy(fontWeight = FontWeight.Medium),
                            color = colors.mutedForeground,
                            modifier = Modifier.padding(horizontal = 6.dp),
                        )
                        PickerGroup {
                            state.archived.forEachIndexed { index, row ->
                                PickerRow(
                                    row = row,
                                    first = index == 0,
                                    renaming = state.renamingId == row.id,
                                    renameValue = state.renameValue,
                                    renameError = state.renameError,
                                    onEvent = onEvent,
                                )
                            }
                        }
                    }
                }

                Column(Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 6.dp)) {
                    QuietRow(onClick = { onEvent(HostPickerEvent.AddHost) }) {
                        Icon(TroupeIcons.Plus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                        Text(
                            HostsCopy.ADD_HOST,
                            style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                            color = colors.foreground,
                        )
                    }
                    QuietRow(onClick = { onEvent(HostPickerEvent.OpenRemoteAccessSettings) }) {
                        Icon(TroupeIcons.Settings, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                        Text(
                            HostsCopy.REMOTE_ACCESS_SETTINGS,
                            style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                            color = colors.foreground,
                        )
                    }
                    QuietRow(onClick = { onEvent(HostPickerEvent.CopyConnectionLog) }) {
                        Icon(TroupeIcons.Copy, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                        Text(
                            if (state.logCopied) HostsCopy.CONNECTION_LOG_COPIED else HostsCopy.COPY_CONNECTION_LOG,
                            style = TroupeTheme.typography.caption,
                            color = colors.mutedForeground,
                        )
                    }
                }
            }
        }

        HostRemoveConfirm(state, onEvent)
    }
}

/** The muted card the picker groups rows in (`ui/mobile-sheet.tsx:390-414`). */
@Composable
private fun PickerGroup(content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.control, TroupeRadii.XlShape, fill = colors.muted)
            .clip(TroupeRadii.XlShape),
    ) {
        content()
    }
}

@Composable
private fun PickerRow(
    row: HostRowUi,
    first: Boolean,
    renaming: Boolean,
    renameValue: String,
    renameError: String?,
    onEvent: (HostPickerEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val divider = if (first) Modifier else Modifier.hairlineTop(colors.popoverEdge, startInset = 44.dp)
    if (renaming) {
        HostRenameForm(
            renameValue = renameValue,
            renameError = renameError,
            onEvent = onEvent,
            modifier = divider.fillMaxWidth().background(colors.foreground.copy(alpha = 0.06f)),
        )
        return
    }
    // The whole row opens the host (`HostSwitcherRow.tsx` row button); the pencil stays its own target.
    Row(
        divider
            .testTag("computer-row")
            .fillMaxWidth()
            .background(if (row.isActive) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f))
            .clickable(
                role = Role.Button,
                onClickLabel = HostsCopy.fill(HostsCopy.OPEN_HOST_ARIA, mapOf("name" to row.name)),
                onClick = { onEvent(HostPickerEvent.SelectHost(row.id)) },
            )
            .heightIn(min = 60.dp)
            .padding(start = 14.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            imageVector = TroupeIcons.Server,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(18.dp),
        )
        Column(
            Modifier
                .weight(1f)
                .clip(TroupeRadii.MdShape)
                .padding(vertical = 2.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(Modifier.weight(1f, fill = false)) {
                    FadingLine(row.name, colors.foreground, style = TroupeTheme.typography.sheetRowTitle, weight = FontWeight.Medium)
                }
                if (row.tag != null) {
                    Tag(
                        if (row.tag == HostTag.ThisComputer) HostsCopy.PICKER_THIS_COMPUTER else HostsCopy.PICKER_THIS_WINDOW,
                    )
                }
                if (row.e2eeOnly) {
                    Icon(
                        imageVector = TroupeIcons.Lock,
                        contentDescription = HostsCopy.LOCK_LABEL,
                        tint = colors.mutedForeground,
                        modifier = Modifier.size(10.dp),
                    )
                }
            }
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Lamp(HostsLogic.lamp(row.status))
                Text(
                    text = HostsLogic.statusLine(row),
                    style = TroupeTheme.typography.sheetRowSubtitle,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
            }
        }
        if (row.tag != HostTag.ThisComputer && row.tag != HostTag.ThisWindow) {
            TroupeIconButton(
                icon = TroupeIcons.Edit,
                contentDescription = HostsCopy.fill(HostsCopy.RENAME_HOST_ARIA, mapOf("name" to row.name)),
                onClick = { onEvent(HostPickerEvent.StartRename(row.id)) },
                size = 32.dp,
                iconSize = 14.dp,
                tint = colors.mutedForeground,
            )
        }
    }
}

/** A host row in rename mode (`HostSwitcherRow.tsx` `HostRenameForm`): the field, an error, Cancel and Save. */
@Composable
internal fun HostRenameForm(
    renameValue: String,
    renameError: String?,
    onEvent: (HostPickerEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier.padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        HostsTextField(
            value = renameValue,
            onValueChange = { onEvent(HostPickerEvent.RenameValueChange(it)) },
            label = "Computer name",
            placeholder = "Computer name",
            onSubmit = { onEvent(HostPickerEvent.SaveRename) },
        )
        if (renameError != null) FormError(renameError)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End)) {
            TroupeButton(
                text = HostsCopy.CANCEL,
                onClick = { onEvent(HostPickerEvent.CancelRename) },
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Sm,
            )
            TroupeButton(
                text = "Save",
                onClick = { onEvent(HostPickerEvent.SaveRename) },
                variant = TroupeButtonVariant.Primary,
                size = TroupeButtonSize.Sm,
            )
        }
    }
}

/** The remove confirm (`HostSwitcher.tsx:807-817`), open while [HostPickerUiState.removeTarget] is set. */
@Composable
internal fun HostRemoveConfirm(state: HostPickerUiState, onEvent: (HostPickerEvent) -> Unit) {
    val removeError = state.removeError
    SheetHost(state.removeTarget) { target ->
        TroupePhoneModal(
            visible = true,
            onDismissRequest = { onEvent(HostPickerEvent.DismissRemove) },
            title = HostsCopy.REMOVE_TITLE,
            message = HostsCopy.fill(HostsCopy.REMOVE_MESSAGE, mapOf("name" to target.name)),
            confirmLabel = HostsCopy.REMOVE,
            onConfirm = { onEvent(HostPickerEvent.ConfirmRemove) },
            dismissLabel = HostsCopy.CANCEL,
            destructive = true,
            body = if (removeError != null) {
                { FormError(removeError) }
            } else {
                null
            },
        )
    }
}
