package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The host switcher (`HostSwitcher`, `components/HostSwitcher.tsx`, phone bottom sheet instead of
 * the web popover): the list of computers, each with one icon, the name, an optional tag, a 10dp
 * lock for an end-to-end-encrypted-only host and one status word beside its lamp. The active host's
 * name sits above the list, as the web popover's header shows it. Add host and Remote access
 * settings are pinned at the foot.
 */
@Composable
fun HostSwitcherSheet(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = "Computers",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        Text(
            text = state.host?.name.orEmpty(),
            style = TroupeTheme.typography.caption,
            color = colors.mutedForeground,
            textAlign = TextAlign.End,
            maxLines = 1,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp).padding(bottom = 4.dp),
        )
        Column(Modifier.fillMaxWidth().padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            state.hosts.forEach { host ->
                HostRow(host = host, onEvent = onEvent)
            }
        }
        Box(
            Modifier
                .fillMaxWidth()
                .hairlineTop(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular)
                .padding(8.dp),
        ) {
            Column {
                ShellActionRow(
                    label = "Add host",
                    icon = TroupeIcons.Plus,
                    onClick = { onEvent(ShellEvent.AddHost) },
                )
                ShellActionRow(
                    label = "Remote access settings",
                    icon = TroupeIcons.Settings,
                    onClick = { onEvent(ShellEvent.OpenRemoteAccessSettings) },
                )
            }
        }
    }
}

@Composable
private fun HostRow(host: HostEntry, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(
                when {
                    host.isActive -> colors.foreground.copy(alpha = 0.10f)
                    else -> pressedRowFill(interaction)
                },
                TroupeRadii.LgShape,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = { onEvent(ShellEvent.SelectHost(host.id)) },
            )
            .padding(horizontal = 6.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (host.kind == HostKind.Local) TroupeIcons.Monitor else TroupeIcons.Server,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(14.dp),
        )
        Column(Modifier.weight(1f)) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = host.name,
                    style = TroupeTheme.typography.body,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                host.tag?.let { tag ->
                    ShellTag(if (tag == HostTag.ThisComputer) "This computer" else "This window")
                }
                if (host.e2eeOnly) {
                    Icon(
                        TroupeIcons.Lock,
                        contentDescription = "End-to-end encrypted only",
                        tint = colors.mutedForeground,
                        // 10dp, as the spec has it (`HostSwitcherRow.tsx:195`). The web glyph is
                        // Hugeicons' circular keyhole, not a padlock, so both clients read alike.
                        modifier = Modifier.size(10.dp),
                    )
                }
            }
            HostStatusLine(host.status, Modifier.padding(top = 2.dp))
        }
    }
}

/** Draws whichever sheet [ShellUiState.sheet] names, in front of the drawer. */
@Composable
fun ShellSheetHost(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    when (val sheet = state.sheet) {
        null -> Unit
        ShellSheet.More -> HeaderMoreSheet(state, onEvent)
        ShellSheet.Projects -> ProjectSwitcherSheet(state, onEvent)
        ShellSheet.Hosts -> HostSwitcherSheet(state, onEvent)
        is ShellSheet.ChatActions -> ChatActionsSheet(sheet, onEvent)
    }
}
