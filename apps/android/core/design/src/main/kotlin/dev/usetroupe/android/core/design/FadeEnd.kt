package dev.usetroupe.android.core.design

import androidx.compose.foundation.ScrollState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

internal val FadeWidth = 24.dp

/**
 * `fade-end` (`index.css:1057-1061`): a one-line label fades out over its last 24dp instead of an
 * ellipsis. Give the text the full row width (`weight(1f)` / `fillMaxWidth()`), `maxLines = 1`,
 * `softWrap = false` and `TextOverflow.Clip`, so a short label never reaches the fade.
 */
fun Modifier.fadeEnd(fade: Dp = FadeWidth): Modifier =
    graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
        .drawWithContent {
            drawContent()
            fadeOut(fade.toPx(), left = 0f)
        }

/** [fadeEnd] of a row that scrolls sideways under [scroll]: less and less as its end comes near. It goes before the scroll. */
fun Modifier.fadeEnd(scroll: ScrollState, fade: Dp = 24.dp): Modifier =
    graphicsLayer { compositingStrategy = if (scroll.value < scroll.maxValue) CompositingStrategy.Offscreen else CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            val hidden = (scroll.maxValue - scroll.value).toFloat()
            if (hidden > 0f) fadeOut(fade.toPx(), left = 1f - (hidden / fade.toPx()).coerceAtMost(1f))
        }

/** Over the last [length] px, down to [left] of the content. */
private fun DrawScope.fadeOut(length: Float, left: Float) {
    val ltr = layoutDirection == LayoutDirection.Ltr
    drawRect(
        brush = Brush.horizontalGradient(
            colors = listOf(Color.Black, Color.Black.copy(alpha = left)),
            startX = if (ltr) size.width - length else length,
            endX = if (ltr) size.width else 0f,
        ),
        blendMode = BlendMode.DstIn,
    )
}
