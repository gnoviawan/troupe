package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow

/**
 * Where every way to connect ends (a-paired): connecting, the host's approval wait, then
 * "<host> is connected" with what this phone may do there.
 */
@Composable
fun PairedScreen(state: PairedUiState, onEvent: (PairedEvent) -> Unit) {
    when (state) {
        is PairedUiState.Connecting -> Column(
            Modifier.fillMaxSize().background(TroupeTheme.colors.background).windowInsetsPadding(WindowInsets.safeDrawing),
        ) {
            PageHeader(state.hostName, line = ConnectCopy.CONNECTING)
            PageLoading(ConnectCopy.connectingTo(state.hostName))
        }
        is PairedUiState.Waiting -> DevicePendingScreen(state.pending) { onEvent(PairedEvent.Pending(it)) }
        is PairedUiState.Connected -> Connected(state, onEvent)
    }
}

@Composable
private fun Connected(state: PairedUiState.Connected, onEvent: (PairedEvent) -> Unit) {
    ConnectScaffold(
        title = state.hostName,
        line = "${ConnectCopy.ONLINE} · ${if (state.viewOnly) ConnectCopy.VIEW_ONLY else ConnectCopy.FULL_CONTROL}",
        lineDot = TroupeTheme.colors.connection,
        footer = {
            GateButton(text = ConnectCopy.OPEN_CHATS, onClick = { onEvent(PairedEvent.OpenChats) })
            GateButton(
                text = ConnectCopy.ADD_ANOTHER,
                onClick = { onEvent(PairedEvent.AddAnother) },
                variant = TroupeButtonVariant.Ghost,
            )
        },
        contentPadding = PaddingValues(0.dp),
    ) {
        val edge = Modifier.padding(horizontal = TroupeLayout.TextEdge)
        Spacer(Modifier.height(28.dp))
        IconTile(TroupeIcons.Monitor, edge, check = true)
        Spacer(Modifier.height(22.dp))
        ConnectHeading(
            ConnectCopy.isConnected(state.hostName),
            TitleSize.Screen,
            edge.semantics { liveRegion = LiveRegionMode.Polite },
        )
        Spacer(Modifier.height(8.dp))
        ConnectBody(ConnectCopy.pairedBody(state.hostName, state.viewOnly), edge)
        SectionLabel(ConnectCopy.WHAT_NOW, top = 26.dp)
        SheetRow(ConnectCopy.START_TASK, subtitle = ConnectCopy.START_TASK_DETAIL, icon = TroupeIcons.MessageSquarePlus)
        SheetRow(ConnectCopy.ANSWER, subtitle = ConnectCopy.ANSWER_DETAIL, icon = TroupeIcons.Hand)
        Spacer(Modifier.height(16.dp))
    }
}
