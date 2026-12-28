package dev.usetroupe.android.core.design

import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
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
            val f = fade.toPx()
            val ltr = layoutDirection == LayoutDirection.Ltr
            drawRect(
                brush = Brush.horizontalGradient(
                    colors = listOf(Color.Black, Color.Transparent),
                    startX = if (ltr) size.width - f else f,
                    endX = if (ltr) size.width else 0f,
                ),
                blendMode = BlendMode.DstIn,
            )
        }
