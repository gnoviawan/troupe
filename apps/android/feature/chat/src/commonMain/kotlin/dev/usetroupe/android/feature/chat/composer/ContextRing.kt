package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme

/** How full the context window is, as a ring round [content]: muted, `warning` when it is nearly full. */
@Composable
internal fun ContextRing(meter: ContextMeter, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    val ink = if (meter.warning) colors.warning else colors.mutedForeground
    val track = colors.mutedForeground.copy(alpha = 0.24f)
    Box(
        modifier.size(22.dp).drawBehind {
            val line = 2.dp.toPx()
            val at = Offset(line / 2, line / 2)
            val round = Size(size.width - line, size.height - line)
            drawArc(track, 0f, 360f, useCenter = false, topLeft = at, size = round, style = Stroke(line))
            drawArc(ink, -90f, 3.6f * meter.percent, useCenter = false, topLeft = at, size = round, style = Stroke(line, cap = StrokeCap.Butt))
        },
        contentAlignment = Alignment.Center,
    ) { content() }
}
