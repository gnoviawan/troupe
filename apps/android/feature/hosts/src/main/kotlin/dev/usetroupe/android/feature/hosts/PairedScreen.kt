package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap

/**
 * Where every way to connect ends (a-paired): connecting, the host's approval wait, then
 * "<host> is connected" with what this phone may do there.
 */
@Composable
fun PairedScreen(state: PairedUiState, onEvent: (PairedEvent) -> Unit) {
    when (state) {
        is PairedUiState.Connecting -> Box(
            Modifier
                .fillMaxSize()
                .background(TroupeTheme.colors.background)
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(horizontal = 20.dp),
            contentAlignment = Alignment.Center,
        ) {
            Row(
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                TroupeSpinner(size = 16.dp)
                Text(
                    text = ConnectCopy.connectingTo(state.hostName),
                    style = TroupeTheme.typography.body,
                    color = TroupeTheme.colors.mutedForeground,
                )
            }
        }
        is PairedUiState.Waiting -> DevicePendingScreen(state.pending) { onEvent(PairedEvent.Pending(it)) }
        is PairedUiState.Connected -> Connected(state, onEvent)
    }
}

@Composable
private fun Connected(state: PairedUiState.Connected, onEvent: (PairedEvent) -> Unit) {
    val colors = TroupeTheme.colors
    ConnectScaffold(
        footer = {
            GateButton(text = ConnectCopy.OPEN_CHATS, onClick = { onEvent(PairedEvent.OpenChats) })
            GateButton(
                text = ConnectCopy.ADD_ANOTHER,
                onClick = { onEvent(PairedEvent.AddAnother) },
                variant = TroupeButtonVariant.Ghost,
            )
        },
    ) {
        Spacer(Modifier.height(48.dp))
        IconTile(TroupeIcons.Monitor, check = true)
        Spacer(Modifier.height(22.dp))
        ConnectHeading(
            ConnectCopy.isConnected(state.hostName),
            TitleSize.Screen,
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
        Spacer(Modifier.height(6.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            StatusWord(ConnectCopy.ONLINE, HostLamp.Connection)
            Text("·", style = TroupeTheme.typography.caption, color = colors.mutedForeground.copy(alpha = 0.5f))
            Text(
                text = if (state.viewOnly) ConnectCopy.VIEW_ONLY else ConnectCopy.FULL_CONTROL,
                style = TroupeTheme.typography.caption,
                color = colors.mutedForeground,
            )
        }
        Spacer(Modifier.height(12.dp))
        ConnectBody(ConnectCopy.pairedBody(state.hostName, state.viewOnly))
        Spacer(Modifier.height(26.dp))
        ConnectLabel(ConnectCopy.WHAT_NOW, Modifier.padding(bottom = 8.dp), heading = true)
        SettingsCard {
            AbilityRow(TroupeIcons.MessageSquarePlus, ConnectCopy.START_TASK, ConnectCopy.START_TASK_DETAIL)
            AbilityRow(
                TroupeIcons.Hand,
                ConnectCopy.ANSWER,
                ConnectCopy.ANSWER_DETAIL,
                Modifier.cardDivider(colors.border),
            )
        }
        Spacer(Modifier.height(16.dp))
    }
}

/** One plain row of what the phone can do: an icon keycap, a title and a muted line. */
@Composable
private fun AbilityRow(icon: ImageVector, title: String, detail: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(36.dp).keycap(TroupeRadii.XlShape), contentAlignment = Alignment.Center) {
            Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(
                text = title,
                style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
            )
            Text(detail, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground)
        }
    }
}
