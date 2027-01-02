package dev.usetroupe.android.feature.projects.shell

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography

/** The one word a computer's state says to a screen reader. */
val HostStatus.word: String
    get() = when (this) {
        HostStatus.Online -> "Online"
        HostStatus.Connecting -> "Connecting"
        HostStatus.Offline -> "Offline"
        HostStatus.NeedsYou -> "Needs you"
    }

/**
 * The shell's text roles beyond the design system's 15sp floor, from the approved phone mockup:
 * 15/21 row titles, 13/18 meta, 12/16 pills. Built once, not per recomposition.
 */
internal object ShellText {
    private val base = TroupeTypography.Default
    val meta: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val pill: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val sectionLabel: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val chip: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val chipOn: TextStyle = chip.copy(fontWeight = FontWeight.Medium)
    val tab: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val badge: TextStyle = base.numeric.copy(fontSize = 10.5.sp, lineHeight = 14.sp, fontWeight = FontWeight.Bold)
}

/** `.needs`: the warning word on a 10% warning wash with its 6dp dot. Never a filled badge. */
@Composable
fun NeedsYouPill(text: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .heightIn(min = 22.dp)
            .background(colors.warning.copy(alpha = 0.10f), RoundedCornerShape(7.dp))
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(6.dp).background(colors.warning, TroupeRadii.Full))
        Text(text = text, style = ShellText.pill, color = colors.warning, maxLines = 1)
    }
}

/**
 * The fill of a pick-one sheet row: `foreground` at 10% while pressed or [selected]. The neutral
 * selection; never a tick.
 */
@Composable
fun selectableRowFill(selected: Boolean, interactionSource: InteractionSource): Color {
    val pressed by interactionSource.collectIsPressedAsState()
    val foreground = TroupeTheme.colors.foreground
    return animateColorAsState(
        if (selected || pressed) foreground.copy(alpha = 0.10f) else foreground.copy(alpha = 0f),
        tween(TroupeDurations.QUICK),
        label = "pick-row-fill",
    ).value
}

/** One line over the tab bar: why nothing can be changed, or what went wrong. The list above it stays where it is. */
@Composable
internal fun TabNote(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.listSecond,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .semantics { liveRegion = LiveRegionMode.Polite }
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, top = 6.dp, bottom = 10.dp),
    )
}
