package dev.usetroupe.android.core.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * One size for all the [labels] of a row: that of [style], or the largest smaller one at which each of them
 * fits a place [width] wide. With two [lines] no word breaks in the middle.
 */
@Composable
fun oneSizeFor(labels: List<AnnotatedString>, style: TextStyle, width: Dp, lines: Int = 1): TextUnit {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(labels, style, width, lines, measurer, density) {
        val smallest = with(density) { 9.dp.toSp() }
        val place = Constraints(maxWidth = with(density) { width.roundToPx() })
        generateSequence(style.fontSize.value) { it - 0.5f }.takeWhile { it > smallest.value }.map { it.sp }.firstOrNull { size ->
            labels.all { label ->
                val drawn = measurer.measure(label, style.copy(fontSize = size), softWrap = lines > 1, maxLines = lines, constraints = place)
                !drawn.hasVisualOverflow && (0 until drawn.lineCount - 1).all { label[drawn.getLineEnd(it) - 1].isWhitespace() }
            }
        } ?: smallest
    }
}
