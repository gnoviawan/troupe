package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePopover
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop

/**
 * The computer picker as the PWA draws it on a phone: `HostSwitcher.tsx:224-324`, a 320dp popover
 * under the host row that opened it (the drawer's, or the offline screen's), never a sheet. Call
 * it as the last child of the full-size box that holds [anchor]'s trigger.
 *
 * Top to bottom: the `Computers` heading with the shown host's name, an error, the saved hosts,
 * the offline panel, the archived group, then Add host, Remote access settings and the Android
 * connection-log row. The remove confirm opens over the whole box, not inside the card.
 */
@Composable
fun BoxScope.HostPickerPopover(
    visible: Boolean,
    anchor: PopoverAnchor,
    state: HostPickerUiState,
    onEvent: (HostPickerEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    TroupePopover(
        visible = visible,
        anchor = anchor,
        onDismissRequest = { onEvent(HostPickerEvent.Close) },
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(start = 6.dp, end = 6.dp, top = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = HostsCopy.PICKER_TITLE,
                    style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f),
                )
                if (state.loading) TroupeSpinner(size = 12.dp)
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
                PopoverHostList(state, state.hosts, label = "Saved hosts", onEvent = onEvent)
            }

            state.offline?.let { offline ->
                Box(Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 8.dp)) {
                    OfflineHostChatsSection(state = offline, onEvent = { onEvent(HostPickerEvent.Offline(it)) })
                }
            }

            if (state.archived.isNotEmpty()) {
                Column(
                    Modifier.fillMaxWidth().hairlineTop(colors.border).padding(top = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(
                        text = HostsCopy.ARCHIVED_GROUP,
                        style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                        color = colors.mutedForeground,
                        modifier = Modifier.padding(horizontal = 6.dp),
                    )
                    PopoverHostList(state, state.archived, label = "Archived hosts", onEvent = onEvent)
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

/** A `ul` of host rows, 2dp apart (`space-y-0.5`). */
@Composable
private fun PopoverHostList(
    state: HostPickerUiState,
    rows: List<HostRowUi>,
    label: String,
    onEvent: (HostPickerEvent) -> Unit,
) {
    Column(
        Modifier.fillMaxWidth().semantics { contentDescription = label },
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        rows.forEach { row ->
            if (state.renamingId == row.id) {
                HostRenameForm(
                    renameValue = state.renameValue,
                    renameError = state.renameError,
                    onEvent = onEvent,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(TroupeRadii.LgShape)
                        .background(TroupeTheme.colors.foreground.copy(alpha = 0.06f)),
                )
            } else {
                PopoverHostRow(row, onEvent)
            }
        }
    }
}

/**
 * One host (`HostSwitcherRow.tsx:194-285`): the row is `rounded-lg`, 6/4dp padding, `foreground`
 * at 10% when it is the shown host. Its open button (44dp tall on touch) holds the glyph, the
 * name with its tag and lock, and the lamp with the status line. A saved remote host also gets
 * Rename, Archive and Remove; they are 32dp here rather than the web's 24dp, for touch.
 */
@Composable
private fun PopoverHostRow(row: HostRowUi, onEvent: (HostPickerEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val local = row.tag == HostTag.ThisComputer
    Row(
        Modifier
            .testTag("computer-row")
            .fillMaxWidth()
            .clip(TroupeRadii.LgShape)
            .background(if (row.isActive) colors.foreground.copy(alpha = 0.10f) else colors.foreground.copy(alpha = 0f))
            .padding(horizontal = 6.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 44.dp)
                .clip(TroupeRadii.MdShape)
                .clickable(
                    role = Role.Button,
                    onClickLabel = HostsCopy.fill(HostsCopy.OPEN_HOST_ARIA, mapOf("name" to row.name)),
                    onClick = { onEvent(HostPickerEvent.SelectHost(row.id)) },
                )
                .padding(4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = if (local) TroupeIcons.Monitor else TroupeIcons.Server,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(14.dp),
            )
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Box(Modifier.weight(1f, fill = false)) {
                        FadingLine(row.name, colors.foreground, weight = FontWeight.Medium)
                    }
                    if (row.tag != null) {
                        Tag(if (local) HostsCopy.PICKER_THIS_COMPUTER else HostsCopy.PICKER_THIS_WINDOW)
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
                    Modifier.padding(top = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Lamp(HostsLogic.lamp(row.status))
                    Text(
                        text = HostsLogic.statusLine(row),
                        style = TroupeTheme.typography.caption,
                        color = colors.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        if (!local && row.tag != HostTag.ThisWindow) {
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                RowAction(TroupeIcons.Edit, HostsCopy.fill(HostsCopy.RENAME_HOST_ARIA, mapOf("name" to row.name))) {
                    onEvent(HostPickerEvent.StartRename(row.id))
                }
                RowAction(
                    if (row.archived) TroupeIcons.ArchiveRestore else TroupeIcons.Archive,
                    "${if (row.archived) HostsCopy.UNARCHIVE else HostsCopy.ARCHIVE} ${row.name}",
                ) { onEvent(HostPickerEvent.ToggleArchive(row.id)) }
                RowAction(TroupeIcons.Trash2, "${HostsCopy.REMOVE} ${row.name}") {
                    onEvent(HostPickerEvent.RequestRemove(row.id))
                }
            }
        }
    }
}

@Composable
private fun RowAction(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    onClick: () -> Unit,
) {
    TroupeIconButton(
        icon = icon,
        contentDescription = label,
        onClick = onClick,
        size = 32.dp,
        iconSize = 12.dp,
        tint = TroupeTheme.colors.mutedForeground,
    )
}
