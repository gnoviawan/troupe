package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.RaisedCardPadding
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/** Lets one new device connect: a QR code and its link, for two minutes. */
@Composable
fun AddDeviceScreen(state: AddDeviceUiState, onEvent: (AddDeviceEvent) -> Unit) {
    HostsPage(title = DevicesCopy.ADD, onBack = { onEvent(AddDeviceEvent.Back) }) {
        ComputerLead(state.computer, state.connected, DevicesCopy.ADD_LEAD)
        if (!state.connected && (state.stage as? AddDeviceStage.Failed)?.message != DevicesCopy.ADD_OFFLINE) RowNote(DevicesCopy.ADD_OFFLINE)
        when (val stage = state.stage) {
            AddDeviceStage.Making -> TroupeSpinner(Modifier.padding(start = TroupeLayout.TextEdge, top = 12.dp), size = 16.dp)
            is AddDeviceStage.Ready -> {
                RaisedCard(Modifier.padding(top = 6.dp), padding = RaisedCardPadding) {
                    Column(
                        Modifier.fillMaxWidth().padding(end = 6.dp, top = 7.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        QrImage(stage.url, DevicesCopy.QR_LABEL, Modifier.widthIn(max = 280.dp).fillMaxWidth())
                        Text(DevicesCopy.timeLeft(stage.secondsLeft), style = TroupeTheme.typography.meta, color = TroupeTheme.colors.mutedForeground)
                        ButtonRow(Modifier.padding(bottom = 4.dp)) {
                            LinkButton(DevicesCopy.COPY_LINK, TroupeIcons.Copy) { onEvent(AddDeviceEvent.Copy) }
                            LinkButton(DevicesCopy.SHARE_LINK, TroupeIcons.Share) { onEvent(AddDeviceEvent.Share) }
                        }
                    }
                }
                Column(
                    Modifier.padding(start = TroupeLayout.TextEdge, end = TroupeLayout.TextEdge, top = 20.dp, bottom = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    StepRow(1) { StepText(DevicesCopy.ADD_STEP_SCAN) }
                    StepRow(2) { StepText(DevicesCopy.ADD_STEP_APPROVE) }
                }
                RowNote(DevicesCopy.LINK_SECRET)
            }
            AddDeviceStage.Expired -> Again(DevicesCopy.EXPIRED, DevicesCopy.NEW_CODE) { onEvent(AddDeviceEvent.NewCode) }
            is AddDeviceStage.Failed ->
                if (stage.canRetry) Again(stage.message, DevicesCopy.TRY_AGAIN) { onEvent(AddDeviceEvent.NewCode) } else RowNote(stage.message)
        }
    }
}

@Composable
private fun LinkButton(text: String, icon: ImageVector, onClick: () -> Unit) =
    TroupeButton(text, onClick, size = TroupeButtonSize.Phone, variant = TroupeButtonVariant.Secondary, leadingIcon = icon)

@Composable
private fun Again(why: String, button: String, onClick: () -> Unit) {
    RaisedCard(Modifier.padding(top = 6.dp), padding = RaisedCardPadding) {
        Text(why, style = TroupeTheme.typography.listSecond, color = TroupeTheme.colors.foreground, modifier = Modifier.padding(bottom = 12.dp))
        TroupeButton(button, onClick, Modifier.fillMaxWidth(), size = TroupeButtonSize.Phone)
    }
}
