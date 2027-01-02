package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.unit.Constraints

/** [full] on one line, or the first of [shorter] that has room there; the last one is cut. [text] draws the words. */
@Composable
internal fun OneLine(full: String, shorter: List<String>, modifier: Modifier = Modifier, text: @Composable (String) -> Unit) {
    val words = listOf(full) + shorter
    Layout(contents = words.map { word -> @Composable { text(word) } }, modifier = modifier) { lines, constraints ->
        val placeables = lines.mapIndexed { i, line ->
            line.single().measure(if (i < lines.lastIndex) Constraints() else constraints.copy(minWidth = 0, minHeight = 0))
        }
        val shown = placeables.firstOrNull { it.width <= constraints.maxWidth } ?: placeables.last()
        layout(shown.width, shown.height) { shown.placeRelative(0, 0) }
    }
}
