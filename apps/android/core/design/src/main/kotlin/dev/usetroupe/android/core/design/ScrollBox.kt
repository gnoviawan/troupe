package dev.usetroupe.android.core.design

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The one part of a card that scrolls. It is as tall as its content, up to [maxHeight], and the bottom
 * edge is soft only while there is more below. The buttons go under it, never in it. In a card that can
 * run out of room, give it `Modifier.weight(1f, fill = false)`: it then gives way before a button does.
 */
@Composable
fun ScrollBox(
    modifier: Modifier = Modifier,
    maxHeight: Dp = TroupeLayout.CardScroll,
    state: ScrollState = rememberScrollState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.heightIn(max = maxHeight).softEnd(state).verticalScroll(state), content = content)
}

/**
 * A command, whole and in Paper Mono, in a [ScrollBox] of at most [maxLines] lines. With
 * [lineNumbers] each line of the command has its number in front, which a screen reader skips.
 */
@Composable
fun CommandBox(
    command: String,
    modifier: Modifier = Modifier,
    maxLines: Int = 6,
    lineNumbers: Boolean = false,
    state: ScrollState = rememberScrollState(),
) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.command
    val height = with(LocalDensity.current) { style.lineHeight.toDp() } * maxLines
    ScrollBox(modifier.fillMaxWidth(), maxHeight = height, state = state) {
        if (!lineNumbers) {
            Text(command, style = style, color = colors.foreground)
            return@ScrollBox
        }
        val lines = remember(command) { command.trimEnd('\n').split('\n') }
        val gutter = with(LocalDensity.current) { (lines.size.toString().length * NUMBER_WIDTH_SP).sp.toDp() }
        lines.forEachIndexed { i, line ->
            Row {
                Text(
                    "${i + 1}",
                    style = style.copy(textAlign = TextAlign.End),
                    color = colors.mutedForeground,
                    modifier = Modifier.width(gutter).clearAndSetSemantics {},
                )
                Text(line, style = style, color = colors.foreground, modifier = Modifier.padding(start = 14.dp).weight(1f))
            }
        }
    }
}

/** One Paper Mono figure at 13sp is 7.9sp wide. */
private const val NUMBER_WIDTH_SP = 8

private val SoftEdge = 34.dp

/** Fades the last 34dp, less and less as the end comes near, so the edge follows the finger. */
private fun Modifier.softEnd(state: ScrollState): Modifier =
    graphicsLayer { compositingStrategy = if (state.canScrollForward) CompositingStrategy.Offscreen else CompositingStrategy.Auto }
        .drawWithContent {
            drawContent()
            val left = (state.maxValue - state.value).toFloat()
            if (!state.canScrollForward || left <= 0f) return@drawWithContent
            val edge = SoftEdge.toPx().coerceAtMost(size.height / 2f)
            val top = size.height - edge
            drawRect(
                brush = Brush.verticalGradient(
                    listOf(Color.Black, Color.Black.copy(alpha = 1f - (left / edge).coerceAtMost(1f))),
                    startY = top,
                    endY = size.height,
                ),
                topLeft = Offset(0f, top),
                blendMode = BlendMode.DstIn,
            )
        }
