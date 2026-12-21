package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import kotlinx.coroutines.delay

/**
 * Allow this phone on <host> (a-device-wait): the 6-digit code large and set apart, where to tap on
 * the computer, and a live waiting row with a timer. "Approve another way" opens a sheet with the
 * headless command. The screen leaves by itself when the host allows the phone. Rejected: ask again
 * or use another computer.
 */
@Composable
fun DevicePendingScreen(state: DevicePendingUiState, onEvent: (DevicePendingEvent) -> Unit) {
    when (state.status) {
        DevicePendingStatus.Waiting -> Box(Modifier.fillMaxSize()) {
            PendingWaiting(state, onEvent)
            val code = state.approvalCode
            if (code != null) {
                TroupeMobileSheet(
                    visible = state.otherWayOpen,
                    onDismissRequest = { onEvent(DevicePendingEvent.DismissOtherWay) },
                    title = ConnectCopy.APPROVE_ANOTHER_WAY,
                    bodyPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 20.dp),
                    bodySpacing = 12.dp,
                ) {
                    Text(ConnectCopy.otherWayRun(state.hostName), style = connectBodyStyle(), color = TroupeTheme.colors.foreground)
                    CommandRow(
                        text = ConnectCopy.approveCommand(code),
                        icon = TroupeIcons.Copy,
                        actionLabel = ConnectCopy.COPY,
                        onAction = { onEvent(DevicePendingEvent.CopyApproveCommand) },
                        confirmCopy = true,
                    )
                    Text(ConnectCopy.OTHER_WAY_DEVICE, style = connectBodyStyle(), color = TroupeTheme.colors.mutedForeground)
                    GateButton(
                        text = ConnectCopy.CLOSE,
                        onClick = { onEvent(DevicePendingEvent.DismissOtherWay) },
                        variant = TroupeButtonVariant.Secondary,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }
        DevicePendingStatus.Rejected -> ConnectScaffold(
            footer = {
                GateButton(text = ConnectCopy.ASK_AGAIN, onClick = { onEvent(DevicePendingEvent.PairAgain) })
                GateButton(
                    text = ConnectCopy.USE_ANOTHER_COMPUTER,
                    onClick = { onEvent(DevicePendingEvent.UseAnotherComputer) },
                    variant = TroupeButtonVariant.Secondary,
                    leadingIcon = TroupeIcons.ArrowRightLeft,
                )
            },
        ) {
            Spacer(Modifier.height(48.dp))
            IconTile(TroupeIcons.ShieldAlert)
            Spacer(Modifier.height(20.dp))
            ConnectHeading(
                ConnectCopy.rejectedTitle(state.hostName),
                TitleSize.Screen,
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            Spacer(Modifier.height(8.dp))
            ConnectBody(ConnectCopy.REJECTED_BODY)
            if (state.error != null) {
                Spacer(Modifier.height(16.dp))
                FormError(state.error)
            }
        }
    }
}

@Composable
private fun PendingWaiting(state: DevicePendingUiState, onEvent: (DevicePendingEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val code = state.approvalCode
    val grouped = code?.let(HostsLogic::formatApprovalCode)
    ConnectScaffold(
        footer = {
            if (code != null) {
                GateButton(
                    text = ConnectCopy.APPROVE_ANOTHER_WAY,
                    onClick = { onEvent(DevicePendingEvent.ApproveAnotherWay) },
                    variant = TroupeButtonVariant.Secondary,
                    leadingIcon = TroupeIcons.Terminal,
                )
            }
            GateButton(
                text = if (state.cancelling) ConnectCopy.CANCELLING else ConnectCopy.CANCEL,
                onClick = { onEvent(DevicePendingEvent.Cancel) },
                variant = TroupeButtonVariant.Ghost,
                enabled = !state.cancelling,
                busy = state.cancelling,
            )
        },
    ) {
        Spacer(Modifier.height(20.dp))
        ConnectHeading(ConnectCopy.allowTitle(state.hostName), TitleSize.Screen)
        Spacer(Modifier.height(6.dp))
        ConnectBody(ConnectCopy.allowBody(state.hostName))
        if (code != null && grouped != null) {
            Spacer(Modifier.height(22.dp))
            GateCard {
                ConnectLabel(ConnectCopy.PHONE_CODE)
                Text(
                    text = grouped,
                    style = TroupeTheme.typography.code.copy(
                        fontSize = 40.sp,
                        lineHeight = 48.sp,
                        letterSpacing = 4.sp,
                    ),
                    color = colors.foreground,
                    maxLines = 1,
                    modifier = Modifier.semantics { contentDescription = code.toList().joinToString(" ") },
                )
            }
        }
        Spacer(Modifier.height(24.dp))
        ConnectLabel(ConnectCopy.onHost(state.hostName), Modifier.padding(bottom = 12.dp), heading = true)
        StepList(
            listOfNotNull(
                ConnectCopy.stepGoTo(state.hostName, state.deviceName),
                grouped?.let(ConnectCopy::stepCheckCode),
                ConnectCopy.stepAllow(state.hostName),
            ),
        )
        Spacer(Modifier.height(24.dp))
        ConnectStrip(StripTone.Muted) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                TroupeSpinner(size = 16.dp)
                Text(
                    text = ConnectCopy.waitingFor(state.hostName),
                    style = TroupeTheme.typography.body,
                    color = colors.foreground,
                    modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                )
                if (state.waitingSinceMs != null) ElapsedSince(state.waitingSinceMs)
            }
        }
        if (state.error != null) {
            Spacer(Modifier.height(16.dp))
            FormError(state.error)
        }
        Spacer(Modifier.height(16.dp))
    }
}

/** `m:ss` since [sinceMs], ticking once a second. Not a live region: it would announce every tick. */
@Composable
private fun ElapsedSince(sinceMs: Long) {
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(sinceMs) {
        while (true) {
            now = System.currentTimeMillis()
            delay(1_000)
        }
    }
    Text(
        text = ConnectCopy.elapsed(now - sinceMs),
        style = TroupeTheme.typography.numeric,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
    )
}

/**
 * Remote access is off on <host> (a-policy-off): a setting on the computer, not a fault on the
 * phone, so the lock is muted and the primary goes to another computer. "Check again" re-checks.
 */
@Composable
fun RemotePolicyOffScreen(state: RemotePolicyOffUiState, onEvent: (RemotePolicyOffEvent) -> Unit) {
    ConnectScaffold(
        footer = {
            GateButton(
                text = ConnectCopy.USE_ANOTHER_COMPUTER,
                onClick = { onEvent(RemotePolicyOffEvent.UseAnotherComputer) },
                leadingIcon = TroupeIcons.ArrowRightLeft,
            )
            GateButton(
                text = ConnectCopy.CHECK_AGAIN,
                onClick = { onEvent(RemotePolicyOffEvent.CheckAgain) },
                variant = TroupeButtonVariant.Ghost,
                enabled = !state.checking,
                busy = state.checking,
            )
        },
    ) {
        Spacer(Modifier.height(28.dp))
        IconTile(TroupeIcons.Lock)
        Spacer(Modifier.height(20.dp))
        ConnectHeading(ConnectCopy.policyTitle(state.hostName), TitleSize.Screen)
        Spacer(Modifier.height(8.dp))
        ConnectBody(ConnectCopy.POLICY_BODY)
        Spacer(Modifier.height(24.dp))
        GateCard {
            ConnectLabel(ConnectCopy.OWNER_CAN, heading = true)
            StepList(ConnectCopy.policySteps(state.hostName))
        }
        if (state.error != null) {
            Spacer(Modifier.height(16.dp))
            FormError(state.error)
        }
        Spacer(Modifier.height(16.dp))
    }
}
