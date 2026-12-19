package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.troupeShadow

/**
 * The chat panel's connection strip (`components/chat/AgentChatPanel.tsx:960-1003`): the
 * "Resuming chat…" row under the header, and the pill over the top-right of [content].
 *
 * The pill is shown by the wiring only after the PWA's 1s grace while reconnecting, and at once for
 * `host-offline`; this composable draws what the state says. [content] is the transcript (or any
 * surface) the pill overlays, so it never pushes the transcript down the way a stacked row would.
 */
@Composable
fun ConnectionBanner(
    state: ConnectionBannerUiState,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit = {},
) {
    Column(modifier.fillMaxSize()) {
        if (state.resuming) ResumingChatRow()
        Box(Modifier.fillMaxWidth().weight(1f)) {
            content()
            if (state.transport != null) {
                TransportPill(
                    state.transport,
                    Modifier.align(Alignment.TopEnd).padding(start = 8.dp, end = 8.dp, top = 8.dp),
                )
            }
        }
    }
}

/** `AgentChatPanel.tsx:960-970`: `border-b border-border/60 bg-muted/30 px-3 py-1.5 text-xs`. */
@Composable
fun ResumingChatRow(modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .background(colors.muted.copy(alpha = 0.3f))
            .hairlineBottom(colors.border.copy(alpha = 0.6f))
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TroupeSpinner(size = 12.dp)
        Text(HostsCopy.RESUMING_CHAT, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
    }
}

/** `AgentChatPanel.tsx:985-1002`: an 8dp lamp and `Reconnecting…` / `Host offline` in a pill. */
@Composable
fun TransportPill(state: TransportState, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = TroupeRadii.Full
    Row(
        modifier
            .troupeShadow(TroupeTheme.shadows.sm, shape, fill = colors.background.copy(alpha = 0.8f))
            .clip(shape)
            .border(TroupeHairline.Regular, colors.border.copy(alpha = 0.6f), shape)
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        StatusDot(
            color = if (state == TransportState.HostOffline) colors.mutedForeground else colors.warning,
            size = 8.dp,
        )
        Text(
            text = if (state == TransportState.HostOffline) HostsCopy.TRANSPORT_HOST_OFFLINE else HostsCopy.TRANSPORT_RECONNECTING,
            style = TroupeTheme.typography.caption,
            color = colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/**
 * THIS device's view-only banner (`components/DeviceChangesBanner.tsx`): the status line, the
 * comparison code while a request is open, the headless command, and the one [DeviceChangesEvent.Ask]
 * action. It renders nothing for another device or once approved (the toast is the host's job).
 */
@Composable
fun DeviceChangesBanner(
    state: DeviceChangesBannerUi,
    onEvent: (DeviceChangesEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    if (state.status == ChangesRequestStatus.None || state.status == ChangesRequestStatus.Approved) return
    val offerAsk = state.status == ChangesRequestStatus.Available ||
        (state.status == ChangesRequestStatus.Refused && state.refusal != ChangesRefusal.Busy)
    val code = if (state.status == ChangesRequestStatus.Requested) state.code else null
    val shape = TroupeRadii.LgShape
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Column(
            Modifier
                .troupeShadow(TroupeTheme.shadows.sm, shape, fill = colors.popover)
                .clip(shape)
                .border(TroupeHairline.Regular, colors.border, shape)
                .padding(horizontal = 12.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (state.status == ChangesRequestStatus.Asking) {
                    TroupeSpinner(size = 12.dp)
                }
                Text(
                    text = if (state.status == ChangesRequestStatus.Requested) {
                        HostsCopy.CHANGES_REQUESTED
                    } else {
                        HostsLogic.changesStatusLine(state.status, state.refusal, state.hostName)
                    },
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (code != null) {
                    Text(
                        text = HostsLogic.formatApprovalCode(code),
                        style = TroupeTheme.typography.code.copy(
                            fontSize = 15.sp,
                            lineHeight = 24.sp,
                            fontWeight = FontWeight.SemiBold,
                            letterSpacing = 1.2.sp,
                        ),
                        color = colors.foreground,
                        maxLines = 1,
                    )
                }
                if (offerAsk) {
                    TroupeButton(
                        text = HostsCopy.MAKE_CHANGES,
                        onClick = { onEvent(DeviceChangesEvent.Ask) },
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.Touch,
                    )
                }
            }
            if (code != null) {
                Text(
                    text = HostsCopy.fill(HostsCopy.CHANGES_HEADLESS, mapOf("code" to HostsLogic.formatApprovalCode(code))),
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                )
            }
        }
    }
}
