package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * This device's pairing gate (`components/DevicePendingScreen.tsx`): waiting for approval with the
 * 6-digit comparison code, or rejected. The screen leaves by itself when the host's gate flips, so
 * there is no back target and no navigation bar; only Cancel or Pair again act.
 */
@Composable
fun DevicePendingScreen(state: DevicePendingUiState, onEvent: (DevicePendingEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    when (state.status) {
        DevicePendingStatus.Waiting -> {
            HostsCenteredScreen {
                Column(
                    Modifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(20.dp),
                ) {
                    TroupeSpinner(size = 24.dp)
                    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            text = HostsCopy.WAITING_TITLE,
                            style = type.dialogTitle.copy(lineHeight = 28.sp),
                            color = colors.foreground,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.semantics { heading() },
                        )
                        Text(
                            text = HostsCopy.WAITING_BODY,
                            style = type.body,
                            color = colors.mutedForeground,
                            textAlign = TextAlign.Center,
                        )
                    }
                    if (state.approvalCode != null) {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clip(TroupeRadii.LgShape)
                                .background(colors.card)
                                .border(dev.usetroupe.android.core.design.TroupeHairline.Regular, colors.border, TroupeRadii.LgShape)
                                .padding(horizontal = 20.dp, vertical = 16.dp)
                                .semantics { liveRegion = LiveRegionMode.Polite },
                        ) {
                            Text(
                                text = HostsCopy.APPROVAL_CODE_LABEL,
                                style = type.row.copy(fontWeight = FontWeight.Medium),
                                color = colors.mutedForeground,
                            )
                            Text(
                                text = HostsLogic.formatApprovalCode(state.approvalCode),
                                style = type.code.copy(fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 2.4.sp),
                                color = colors.foreground,
                                modifier = Modifier.padding(top = 4.dp),
                            )
                        }
                    }
                    if (state.error != null) FormError(state.error)
                    GateButton(
                        text = if (state.cancelling) HostsCopy.CANCELLING else HostsCopy.CANCEL,
                        onClick = { onEvent(DevicePendingEvent.Cancel) },
                        variant = TroupeButtonVariant.Secondary,
                        enabled = !state.cancelling,
                        busy = state.cancelling,
                    )
                }
            }
        }

        DevicePendingStatus.Rejected -> {
            HostsCenteredScreen {
                GateAlertBody(
                    title = HostsCopy.REJECTED_TITLE,
                    body = HostsCopy.REJECTED_BODY,
                    error = state.error,
                ) {
                    GateButton(
                        text = if (state.clearing) HostsCopy.CLEARING else HostsCopy.PAIR_AGAIN,
                        onClick = { onEvent(DevicePendingEvent.PairAgain) },
                        enabled = !state.clearing,
                        busy = state.clearing,
                    )
                }
            }
        }
    }
}

/**
 * `components/RemotePolicyOffScreen.tsx`: an administrator turned remote access off. Try again
 * re-checks the gate; the screen has no other action.
 */
@Composable
fun RemotePolicyOffScreen(state: RemotePolicyOffUiState, onEvent: (RemotePolicyOffEvent) -> Unit) {
    HostsCenteredScreen {
        GateAlertBody(
            title = HostsCopy.POLICY_OFF_TITLE,
            body = HostsCopy.POLICY_OFF_BODY,
            error = state.error,
        ) {
            GateButton(
                text = if (state.checking) HostsCopy.CHECKING else HostsCopy.TRY_AGAIN,
                onClick = { onEvent(RemotePolicyOffEvent.TryAgain) },
                enabled = !state.checking,
                busy = state.checking,
            )
        }
    }
}

/** The 48dp destructive chip, centred title and body shared by the two refusal gates. */
@Composable
private fun GateAlertBody(
    title: String,
    body: String,
    error: String?,
    action: @Composable () -> Unit,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Column(
        Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Assertive },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Box(
            Modifier.size(48.dp).clip(TroupeRadii.Full).background(colors.destructive.copy(alpha = 0.1f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(TroupeIcons.ShieldAlert, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(24.dp))
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = title,
                style = type.dialogTitle.copy(lineHeight = 28.sp),
                color = colors.foreground,
                textAlign = TextAlign.Center,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                text = body,
                style = type.body,
                color = colors.mutedForeground,
                textAlign = TextAlign.Center,
            )
        }
        if (error != null) FormError(error)
        action()
    }
}
