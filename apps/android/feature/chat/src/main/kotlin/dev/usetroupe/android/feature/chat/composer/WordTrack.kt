package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animateIntAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap

/** The room round the words in a track. */
private val TrackInset = 3.dp

/** How many pixels each of [choices] takes, its sides included. */
@Composable
private fun wordWidths(choices: List<OptionChoice>): List<Int> {
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val density = LocalDensity.current
    val style = TroupeTheme.typography.control
    return remember(choices, style, density) {
        choices.map { measurer.measure(it.name, style, softWrap = false, maxLines = 1).size.width + with(density) { 11.dp.roundToPx() } * 2 }
    }
}

/** How wide a [WordTrack] with [choices] is. */
@Composable
internal fun wordTrackWidth(choices: List<OptionChoice>): Dp {
    val words = wordWidths(choices).sum()
    return with(LocalDensity.current) { words.toDp() } + TrackInset * 2
}

/** Pick one of a few words, each as wide as it is long. The picked one is the neutral keycap, which slides to the next. */
@Composable
internal fun WordTrack(label: String, choices: List<OptionChoice>, selected: String, onSelect: (String) -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    val widths = wordWidths(choices)
    val lefts = widths.runningFold(0, Int::plus)
    val at = choices.indexOfFirst { it.value == selected }
    Box(
        modifier
            .semantics { contentDescription = label }
            .alpha(if (enabled) 1f else 0.5f)
            .height(with(density) { 20.sp.toDp() } + (6.dp + TrackInset) * 2)
            .background(colors.muted, TroupeRadii.SegmentShape)
            .selectableGroup()
            .padding(TrackInset),
    ) {
        if (at >= 0) {
            val slide: AnimationSpec<Int> = if (TroupeTheme.reducedMotion) snap() else tween(TroupeDurations.SEGMENT, easing = TroupeEasing.Out)
            val left by animateIntAsState(lefts[at], slide, label = "track-left")
            val width by animateIntAsState(widths[at], slide, label = "track-width")
            Box(Modifier.offset { IntOffset(left, 0) }.width(with(density) { width.toDp() }).fillMaxHeight().keycap(TroupeRadii.TileShape, raised = true))
        }
        Row {
            choices.forEachIndexed { i, choice ->
                Box(
                    Modifier
                        .width(with(density) { widths[i].toDp() })
                        .fillMaxHeight()
                        .selectable(i == at, interactionSource = null, indication = null, enabled = enabled, role = Role.RadioButton) { onSelect(choice.value) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(choice.name, style = TroupeTheme.typography.control, color = if (i == at) colors.foreground else colors.mutedForeground, maxLines = 1, softWrap = false)
                }
            }
        }
    }
}
