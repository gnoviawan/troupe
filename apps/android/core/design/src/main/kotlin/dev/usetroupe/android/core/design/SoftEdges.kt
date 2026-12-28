package dev.usetroupe.android.core.design

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

/** `softEdges` for a lazy list: both ends fade while there is more past them. */
fun Modifier.softEdges(list: LazyListState): Modifier = soft(Orientation.Vertical, SoftEdge, before = { list.hiddenBefore }, after = { list.hiddenAfter })

/** The same for something that scrolls sideways under [scroll]. It goes before the scroll. */
fun Modifier.softSides(scroll: ScrollState): Modifier =
    soft(Orientation.Horizontal, 28.dp, before = { scroll.value.toFloat() }, after = { (scroll.maxValue - scroll.value).toFloat() })

private val LazyListState.hiddenBefore: Float
    get() = if (firstVisibleItemIndex > 0) Float.MAX_VALUE else firstVisibleItemScrollOffset.toFloat()

private val LazyListState.hiddenAfter: Float
    get() {
        val info = layoutInfo
        val last = info.visibleItemsInfo.lastOrNull() ?: return 0f
        if (last.index < info.totalItemsCount - 1) return Float.MAX_VALUE
        return (last.offset + last.size + info.afterContentPadding - info.viewportEndOffset).toFloat()
    }

private fun Modifier.soft(along: Orientation, edge: Dp, before: () -> Float, after: () -> Float): Modifier =
    graphicsLayer { compositingStrategy = if (before() > 0f || after() > 0f) CompositingStrategy.Offscreen else CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            val turned = along == Orientation.Horizontal && layoutDirection == LayoutDirection.Rtl
            fade(along, edge.toPx(), hidden = if (turned) after() else before(), start = true)
            fade(along, edge.toPx(), hidden = if (turned) before() else after(), start = false)
        }

/** Takes one end away, all of it once [hidden] is as long as the [edge]. */
private fun ContentDrawScope.fade(along: Orientation, edge: Float, hidden: Float, start: Boolean) {
    if (hidden <= 0f) return
    val length = if (along == Orientation.Vertical) size.height else size.width
    val reach = edge.coerceAtMost(length / 2f)
    val from = if (start) reach else length - reach
    val to = if (start) 0f else length
    val inks = listOf(Color.Black, Color.Black.copy(alpha = 1f - (hidden / reach).coerceAtMost(1f)))
    if (along == Orientation.Vertical) {
        drawRect(Brush.verticalGradient(inks, startY = from, endY = to), Offset(0f, minOf(from, to)), Size(size.width, reach), blendMode = BlendMode.DstIn)
    } else {
        drawRect(Brush.horizontalGradient(inks, startX = from, endX = to), Offset(minOf(from, to), 0f), Size(reach, size.height), blendMode = BlendMode.DstIn)
    }
}
