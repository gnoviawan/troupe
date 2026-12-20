package dev.usetroupe.android.feature.projects.shell

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.troupeShadow

/**
 * Small shell-only pieces, built here because :core:design has no equivalent yet.
 */

/**
 * The picker's status line (`shared/remote-access/status.ts:55-69`): a 6dp lamp and one word.
 * Connecting swaps the lamp for a 12dp spinner.
 */
@Composable
fun HostStatusLine(status: HostStatus, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (status == HostStatus.Connecting) {
            TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
        } else {
            val dot = when (status) {
                HostStatus.Online -> colors.connection
                HostStatus.NeedsYou -> colors.warning
                else -> colors.mutedForeground.copy(alpha = 0.5f)
            }
            Box(Modifier.size(6.dp).background(dot, TroupeRadii.Full))
        }
        Text(
            text = status.word,
            style = TroupeTheme.typography.caption,
            color = if (status == HostStatus.NeedsYou) colors.warning else colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/** The pressed fill of a plain row. */
@Composable
fun pressedRowFill(interactionSource: InteractionSource): Color {
    val pressed by interactionSource.collectIsPressedAsState()
    return animateColorAsState(
        if (pressed) TroupeTheme.colors.secondary else Color.Transparent,
        tween(TroupeDurations.PRESS),
        label = "row-fill",
    ).value
}

/** The one word a computer's state says, in the chip, the sheet and their TalkBack labels. */
val HostStatus.word: String
    get() = when (this) {
        HostStatus.Online -> "Online"
        HostStatus.Connecting -> "Connecting"
        HostStatus.Offline -> "Offline"
        HostStatus.NeedsYou -> "Needs you"
    }

/**
 * The shell's text roles beyond the design system's 15sp floor, from the approved phone mockup:
 * 15/21 row titles, 13/18 meta, 12/16 times and pills. Built once, not per recomposition.
 */
internal object ShellText {
    private val base = TroupeTypography.Default
    val rowTitle: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 21.sp, fontWeight = FontWeight.Medium)
    val meta: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp)
    val time: TextStyle = base.numeric.copy(fontSize = 12.sp, lineHeight = 16.sp)
    val pill: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val sectionLabel: TextStyle = base.row.copy(fontSize = 13.sp, lineHeight = 18.sp, fontWeight = FontWeight.Medium)
    val largeTitle: TextStyle = base.row.copy(
        fontSize = 28.sp,
        lineHeight = 34.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.4).sp,
    )
    val chip: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val chipOn: TextStyle = chip.copy(fontWeight = FontWeight.Medium)
    val chipCount: TextStyle = base.numeric.copy(fontSize = 12.sp, lineHeight = 16.sp)
    val tab: TextStyle = base.row.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
    val badge: TextStyle = base.numeric.copy(fontSize = 10.5.sp, lineHeight = 14.sp, fontWeight = FontWeight.Bold)
    val barChip: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
    val barTitle: TextStyle = base.row.copy(fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.Medium)
    val welcome: TextStyle = base.row.copy(
        fontSize = 24.sp,
        lineHeight = 30.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.3).sp,
    )
    val body: TextStyle = base.body.copy(lineHeight = 22.sp)
    val starter: TextStyle = base.row.copy(lineHeight = 21.sp)
}

/** `.list` / `.b-grp`: the 16dp card Home rows and starters sit in. */
val ShellCardShape: Shape = RoundedCornerShape(16.dp)

/**
 * The mockup's `--s-card` surface: [fill] (the `card` token when unspecified) with the card shadow.
 * Dark draws it as a 0.5dp `border` ring, light as the layered card shadow (the `composer` token).
 */
fun Modifier.shellCard(shape: Shape = ShellCardShape, fill: Color = Color.Unspecified): Modifier = composed {
    val colors = TroupeTheme.colors
    val surface = troupeShadow(TroupeTheme.shadows.composer, shape, fill = fill.takeOrElse { colors.card })
    if (colors.isDark) surface.border(TroupeHairline.Thin, colors.border, shape) else surface
}

/** A 0.5dp `border` hairline between rows, starting [start] in from the leading edge. */
@Composable
fun ShellHairline(start: Dp) {
    Box(
        Modifier
            .fillMaxWidth()
            .padding(start = start)
            .height(TroupeHairline.Thin)
            .background(TroupeTheme.colors.border),
    )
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

/** The dimmed middle dot between meta segments (`.sep`). */
@Composable
fun MetaDot() {
    Text(text = "·", style = ShellText.meta, color = TroupeTheme.colors.mutedForeground.copy(alpha = 0.5f))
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

/** `.lt`: the large screen title under the app bar. */
@Composable
fun ShellLargeTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text,
        style = ShellText.largeTitle,
        color = TroupeTheme.colors.foreground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 12.dp)
            .semantics { heading() },
    )
}

/** `.sh`: a section label over a card. */
@Composable
fun ShellSectionLabel(text: String, modifier: Modifier = Modifier, trailing: String? = null) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = text,
            style = ShellText.sectionLabel,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        if (trailing != null) {
            Text(text = trailing, style = ShellText.chipCount, color = colors.mutedForeground)
        }
    }
}
