package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.unit.Constraints

/** [full] on one line, or [short] where that has no room for it. [text] draws the words. */
@Composable
internal fun OneLine(full: String, short: String, modifier: Modifier = Modifier, text: @Composable (String) -> Unit) {
    val whole = @Composable { text(full) }
    val less = @Composable { if (short != full) text(short) }
    Layout(contents = listOf(whole, less), modifier = modifier) { (wholes, shorts), constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val brief = shorts.firstOrNull()?.measure(loose)
        val long = wholes.single().measure(if (brief == null) loose else Constraints())
        val shown = if (brief == null || long.width <= constraints.maxWidth) long else brief
        layout(shown.width, shown.height) { shown.placeRelative(0, 0) }
    }
}
