package dev.usetroupe.android.feature.hosts

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The strip under the header while the shown computer has been reconnecting for 10 to 30 s
 * (a-reconnecting). Null renders nothing; it slides in and out, and swaps at once under reduced
 * motion. [modifier] goes on the strip itself, so its margins leave with it.
 */
@Composable
fun ReconnectStrip(state: ReconnectStripUi?, onEvent: (ReconnectStripEvent) -> Unit, modifier: Modifier = Modifier) {
    if (TroupeTheme.reducedMotion) {
        if (state != null) ReconnectStripBody(state, onEvent, modifier)
        return
    }
    // The last shown state keeps the strip's words on screen while it animates out.
    var last by remember { mutableStateOf(state) }
    LaunchedEffect(state) { if (state != null) last = state }
    val shown = state ?: last
    AnimatedVisibility(
        visible = state != null,
        enter = expandVertically(tween(TroupeDurations.FAST, easing = TroupeEasing.Out)) +
            fadeIn(tween(TroupeDurations.FAST, easing = TroupeEasing.Out)),
        exit = shrinkVertically(tween(TroupeDurations.QUICK, easing = TroupeEasing.Out)) +
            fadeOut(tween(TroupeDurations.QUICK, easing = TroupeEasing.Out)),
    ) {
        if (shown != null) ReconnectStripBody(shown, onEvent, modifier)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ReconnectStripBody(state: ReconnectStripUi, onEvent: (ReconnectStripEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    ConnectStrip(StripTone.Connection, modifier) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            TroupeSpinner(size = 16.dp)
            Text(
                text = ConnectCopy.reconnectingTo(state.hostName),
                style = type.body.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                modifier = Modifier.weight(1f),
            )
            Text(ConnectCopy.seconds(state.seconds), style = type.numeric, color = colors.mutedForeground, maxLines = 1)
        }
        Text(ConnectCopy.showingFrom(state.staleSince), style = connectBodyStyle(), color = colors.secondaryForeground)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TroupeButton(
                text = ConnectCopy.RETRY_NOW,
                onClick = { onEvent(ReconnectStripEvent.RetryNow) },
                variant = TroupeButtonVariant.Secondary,
                size = TroupeButtonSize.Touch,
                leadingIcon = TroupeIcons.RefreshCw,
            )
            TroupeButton(
                text = ConnectCopy.SWITCH_COMPUTER,
                onClick = { onEvent(ReconnectStripEvent.SwitchComputer) },
                variant = TroupeButtonVariant.Ghost,
                size = TroupeButtonSize.Touch,
                leadingIcon = TroupeIcons.ArrowRightLeft,
            )
        }
    }
}
