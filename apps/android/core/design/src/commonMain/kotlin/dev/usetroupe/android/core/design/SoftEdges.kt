package dev.usetroupe.android.core.design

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

/** `softEdges` for a lazy list: both ends fade while there is more past them. */
fun Modifier.softEdges(list: LazyListState): Modifier =
    graphicsLayer { compositingStrategy = if (list.hiddenBefore > 0f || list.hiddenAfter > 0f) CompositingStrategy.Offscreen else CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            fade(list.hiddenBefore, start = true)
            fade(list.hiddenAfter, start = false)
        }

private val LazyListState.hiddenBefore: Float
    get() = if (firstVisibleItemIndex > 0) Float.MAX_VALUE else firstVisibleItemScrollOffset.toFloat()

private val LazyListState.hiddenAfter: Float
    get() {
        val info = layoutInfo
        val last = info.visibleItemsInfo.lastOrNull() ?: return 0f
        if (last.index < info.totalItemsCount - 1) return Float.MAX_VALUE
        return (last.offset + last.size + info.afterContentPadding - info.viewportEndOffset).toFloat()
    }

/** Takes one end away, all of it once [hidden] is as long as the edge. */
private fun ContentDrawScope.fade(hidden: Float, start: Boolean) {
    if (hidden <= 0f) return
    val reach = SoftEdge.toPx().coerceAtMost(size.height / 2f)
    val from = if (start) reach else size.height - reach
    val to = if (start) 0f else size.height
    val inks = listOf(Color.Black, Color.Black.copy(alpha = 1f - (hidden / reach).coerceAtMost(1f)))
    drawRect(Brush.verticalGradient(inks, startY = from, endY = to), Offset(0f, minOf(from, to)), Size(size.width, reach), blendMode = BlendMode.DstIn)
}
