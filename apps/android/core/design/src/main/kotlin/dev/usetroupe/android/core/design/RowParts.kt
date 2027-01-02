package dev.usetroupe.android.core.design

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

/**
 * Where the words of a row, a label and a note start: 28dp on a page, 24dp in a sheet, 20dp in a
 * [RaisedCard]. The surface sets it, so the same row fits all three.
 */
val LocalTextEdge = compositionLocalOf { TroupeLayout.TextEdge }

/** Where a row ends: 20dp from the side on a page and in a sheet, 14dp in a [RaisedCard]. The surface sets it. */
val LocalRowEnd = compositionLocalOf { TroupeLayout.RowEnd }

/** From here on a title takes two lines and a value goes under it, so large text is still read. */
private const val LARGE_TEXT = 1.5f

@Composable
fun largeText(): Boolean = LocalDensity.current.fontScale >= LARGE_TEXT

/** A phone narrower than the 360dp the pages are drawn for. */
@Composable
fun narrowPhone(): Boolean = LocalConfiguration.current.screenWidthDp < 360

/** Two parts of a line often do not both fit here, so one of them may go under the other. */
@Composable
internal fun tightLine(): Boolean = narrowPhone() || LocalDensity.current.fontScale > 1.3f

/** A name on one line that fades at the end; two lines at a large text size. */
@Composable
internal fun NameLine(text: CharSequence, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    val large = largeText()
    Text(
        text = text.annotated(),
        style = style,
        color = color,
        maxLines = if (large) 2 else 1,
        softWrap = large,
        overflow = if (large) TextOverflow.Ellipsis else TextOverflow.Clip,
        modifier = modifier.fillMaxWidth().then(if (large) Modifier else Modifier.fadeEnd()),
    )
}

/** The room one line of [text] takes. Large text grows less than its sp say, so this measures it. */
@Composable
internal fun sizeOf(text: String, style: TextStyle): DpSize {
    val px = rememberTextMeasurer().measure(text, style, maxLines = 1, softWrap = false).size
    return with(LocalDensity.current) { DpSize(px.width.toDp(), px.height.toDp()) }
}

/** Text of a slot that takes a plain string or one with coloured parts. */
internal fun CharSequence.annotated(): AnnotatedString = this as? AnnotatedString ?: AnnotatedString(toString())

/** Lets a child of a Row take at most [fraction] of the width that is left. */
internal fun Modifier.widthAtMost(fraction: Float): Modifier = layout { measurable, constraints ->
    val max = (constraints.maxWidth * fraction).toInt()
    val placeable = measurable.measure(constraints.copy(minWidth = 0, maxWidth = max))
    layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
}

/** An arrow or chevron that points the way the language reads. */
fun Modifier.mirrorInRtl(): Modifier = composed {
    if (LocalLayoutDirection.current == LayoutDirection.Rtl) Modifier.graphicsLayer { scaleX = -1f } else Modifier
}

/**
 * A pressed row fills with 7% `foreground`, after 50ms, so a thumb that starts to scroll does not
 * light it up. Put it after the row's `clickable`: a switch inside the row then keeps its press to itself.
 */
fun Modifier.pressFill(enabled: Boolean = true): Modifier = composed {
    val ink = TroupeTheme.colors.foreground
    val reduced = TroupeTheme.reducedMotion
    var pressed by remember { mutableStateOf(false) }
    val amount = animateFloatAsState(
        targetValue = if (pressed && enabled) 1f else 0f,
        animationSpec = when {
            reduced -> snap()
            pressed -> tween(TroupeDurations.ROW_FILL_IN, easing = TroupeEasing.Out)
            else -> tween(TroupeDurations.QUICK, easing = TroupeEasing.Out)
        },
        label = "row-press",
    )
    drawBehind { if (amount.value > 0f) drawRect(ink.copy(alpha = 0.07f * amount.value)) }
        .pointerInput(enabled) {
            if (!enabled) return@pointerInput
            awaitEachGesture {
                awaitFirstDown()
                val over = withTimeoutOrNull(TroupeDurations.ROW_FILL_AFTER.toLong()) {
                    waitForUpOrCancellation()
                    true
                }
                if (over == null) {
                    pressed = true
                    try {
                        waitForUpOrCancellation()
                    } finally {
                        pressed = false
                    }
                }
            }
        }
}

internal val RowTileSize = 32.dp

/** A 32dp square at the start of a row, for a connector's or an agent's mark. A project has its [ProjectTile]. */
@Composable
fun RowTile(modifier: Modifier = Modifier, size: Dp = RowTileSize, ground: Color = TroupeTheme.colors.muted, content: @Composable () -> Unit) {
    Box(modifier.size(size).background(ground, TroupeRadii.TileShape), contentAlignment = Alignment.Center) { content() }
}

/** A sentence between rows: what a list is for, or why it is empty. */
@Composable
fun RowNote(text: CharSequence, modifier: Modifier = Modifier) {
    Text(
        text = text.annotated(),
        style = TroupeTheme.typography.listSecond,
        color = TroupeTheme.colors.mutedForeground,
        modifier = modifier.fillMaxWidth().padding(start = LocalTextEdge.current, end = LocalTextEdge.current, top = 6.dp, bottom = 6.dp),
    )
}

/** The one line in a list: over a row that deletes. */
@Composable
fun RowDivider(modifier: Modifier = Modifier) {
    val edge = LocalTextEdge.current
    Box(
        modifier
            .fillMaxWidth()
            .padding(horizontal = edge, vertical = 8.dp)
            .height(TroupeHairline.Thin)
            .background(TroupeTheme.colors.border),
    )
}
