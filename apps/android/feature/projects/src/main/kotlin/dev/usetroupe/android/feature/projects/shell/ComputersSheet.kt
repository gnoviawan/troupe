package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * `#b-switch-computer`: every paired computer with its state in words, the one in use on the
 * neutral fill, then Add a computer and Manage computers. Offline computers stay listed; picking
 * one still switches.
 */
@Composable
fun ComputersSheet(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = "Computers",
        bodySpacing = 10.dp,
    ) {
        if (state.hosts.isNotEmpty()) {
            SheetGroup {
                state.hosts.forEach { host ->
                    HostRow(host = host, onClick = { onEvent(ShellEvent.SelectHost(host.id)) })
                }
            }
        }
        SheetGroup {
            SheetRow(title = "Add a computer", icon = TroupeIcons.Plus, onClick = { onEvent(ShellEvent.AddHost) })
            SheetRow(
                title = "Manage computers",
                icon = TroupeIcons.Settings,
                chevron = true,
                onClick = { onEvent(ShellEvent.OpenManageComputers) },
            )
        }
    }
}

/** `Studio, Online, via relay`. */
internal fun hostRowLabel(host: HostEntry): String =
    listOfNotNull(host.name, host.status.word, host.detail).joinToString(", ")

@Composable
private fun HostRow(host: HostEntry, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val label = hostRowLabel(host)
    PickRow(
        modifier = Modifier
            .background(selectableRowFill(host.isActive, interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics {
                contentDescription = label
                selected = host.isActive
            },
        lead = {
            Tile {
                Icon(TroupeIcons.Monitor, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
            }
        },
        title = host.name,
        meta = {
            HostStatusLine(host.status)
            host.detail?.let { detail ->
                MetaDot()
                Text(
                    text = detail,
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        },
        trailing = null,
    )
}
