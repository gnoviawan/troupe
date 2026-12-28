package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateIntAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.softSides

/** The room round the words in a track. */
private val TrackInset = 3.dp

/** Words of a track get a size smaller when there are more of them than this. */
private const val MANY_WORDS = 5

/** The two sizes of a track: the effort's, and the one at the end of a line. */
internal enum class TrackSize(val side: Dp, val over: Dp) {
    Full(side = 8.dp, over = 9.dp),
    Small(side = 11.dp, over = 6.dp),
}

/** How high a track of [size] is; it grows with the text size, the same for whatever stands in it. */
@Composable
internal fun trackHeight(size: TrackSize): Dp = with(LocalDensity.current) { 20.sp.toDp() } + (size.over + TrackInset) * 2

@Composable
private fun wordStyle(count: Int): TextStyle = TroupeTheme.typography.control.let { if (count > MANY_WORDS) it.copy(fontSize = 13.sp) else it }

/** How many pixels each of [words] takes in a track of [size], its sides included. */
@Composable
private fun wordWidths(words: List<String>, size: TrackSize): List<Int> {
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val density = LocalDensity.current
    val style = wordStyle(words.size)
    val side = if (words.size > MANY_WORDS) 6.dp else size.side
    return remember(words, size, style, density) {
        words.map { measurer.measure(it, style, softWrap = false, maxLines = 1).size.width + with(density) { side.roundToPx() } * 2 }
    }
}

/** How wide a small track with [choices] is. */
@Composable
internal fun smallTrackWidth(choices: List<OptionChoice>): Dp {
    val words = wordWidths(choices.map { it.name }, TrackSize.Small).sum()
    return with(LocalDensity.current) { words.toDp() } + TrackInset * 2
}

/**
 * Pick one of a few words, each as wide as it is long. The picked one is the neutral keycap, which slides to the
 * next. A [TrackSize.Full] one fills its place; what does not fit scrolls sideways, and opens with the picked one
 * in view.
 */
@Composable
internal fun WordTrack(
    label: String,
    choices: List<OptionChoice>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
    size: TrackSize = TrackSize.Full,
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    val density = LocalDensity.current
    val style = wordStyle(choices.size)
    val natural = wordWidths(choices.map { it.name }, size)
    val at = choices.indexOfFirst { it.value == selected }
    BoxWithConstraints(modifier.height(trackHeight(size)).semantics { contentDescription = label }.alpha(if (enabled) 1f else 0.5f)) {
        val inset = with(density) { TrackInset.roundToPx() }
        val spare = if (size == TrackSize.Full) (constraints.maxWidth - inset * 2 - natural.sum()).coerceAtLeast(0) else 0
        val widths = natural.map { it + spare / choices.size }
        val lefts = widths.runningFold(0, Int::plus)
        val scroll = remember(choices.map { it.value }) {
            ScrollState(if (at < 0) 0 else (lefts[at] + widths[at] / 2 + inset - constraints.maxWidth / 2).coerceAtLeast(0))
        }
        Box(
            Modifier
                .then(if (size == TrackSize.Full) Modifier.fillMaxWidth() else Modifier)
                .softSides(scroll)
                .clip(TroupeRadii.SegmentShape)
                .background(colors.muted)
                .horizontalScroll(scroll)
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
                    val open = enabled && !choice.unavailable
                    Box(
                        Modifier
                            .width(with(density) { widths[i].toDp() })
                            .fillMaxHeight()
                            .selectable(i == at, interactionSource = null, indication = null, enabled = open, role = Role.RadioButton) { onSelect(choice.value) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            choice.name,
                            style = style,
                            color = if (choice.unavailable) colors.disabledForeground else if (i == at) colors.foreground else colors.mutedForeground,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }
            }
        }
    }
}

/** The place of a [WordTrack] while its words are asked for: a quiet band of light goes through it. */
@Composable
internal fun WaitingTrack(label: String, modifier: Modifier = Modifier) {
    val ink = TroupeTheme.colors.foreground.copy(alpha = 0.07f)
    val sweep = if (TroupeTheme.reducedMotion) {
        null
    } else {
        rememberInfiniteTransition(label = "waiting-track").animateFloat(-0.6f, 1f, infiniteRepeatable(tween(WAIT_SWEEP_MS, easing = LinearEasing)), label = "waiting-sweep")
    }
    Box(
        modifier
            .fillMaxWidth()
            .height(trackHeight(TrackSize.Full))
            .clip(TroupeRadii.SegmentShape)
            .background(TroupeTheme.colors.muted)
            .drawBehind {
                val from = size.width * (sweep?.value ?: return@drawBehind)
                val band = size.width * 0.6f
                drawRect(Brush.horizontalGradient(listOf(Color.Transparent, ink, Color.Transparent), startX = from, endX = from + band), Offset(from, 0f), Size(band, size.height))
            }
            .semantics { contentDescription = label },
    )
}

private const val WAIT_SWEEP_MS = 1_100

/** The same place with [words] in it, and what can be done about them. */
@Composable
internal fun SayingTrack(words: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Row(
        modifier.fillMaxWidth().height(trackHeight(TrackSize.Full)).background(TroupeTheme.colors.muted, TroupeRadii.SegmentShape).padding(start = 12.dp, end = if (action == null) 12.dp else 0.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            words,
            style = TroupeTheme.typography.listSecond,
            color = TroupeTheme.colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        action?.invoke()
    }
}
