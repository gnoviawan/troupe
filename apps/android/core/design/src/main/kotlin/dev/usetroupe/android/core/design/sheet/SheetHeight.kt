package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The most a sheet takes of the room over the keyboard. */
internal const val MAX_HEIGHT = 0.9f

/** The height of a view that nothing in it can change. */
@Immutable
sealed interface SheetHeight {
    /** [sheetFrameHeight], or what the view [needs] under the title of the sheet when that is less. */
    data class Frame(val needs: Dp = Dp.Infinity) : SheetHeight

    /** 90% of the room: a page to read. */
    data object Page : SheetHeight
}

/**
 * A sheet that keeps its height is this tall, so what stands at its top is in reach of a thumb: 72% of
 * the [screen], at most 600dp, and never more than 90% of the [room] over the keyboard. On a [screen]
 * lower than 500dp, a phone on its side or half of one, all of it is in reach, so it takes the 90%.
 */
fun sheetFrameHeight(room: Dp, screen: Dp): Dp = minOf(if (screen < 500.dp) screen else screen * 0.72f, 600.dp, room * MAX_HEIGHT)

/** All the height there is but for [spare], and no more than it [needs]. */
internal fun Modifier.fillHeightBut(spare: Dp, needs: Dp): Modifier = layout { measurable, constraints ->
    val height = (constraints.maxHeight - spare.roundToPx()).coerceAtMost(needs.roundToPx()).coerceIn(constraints.minHeight, constraints.maxHeight)
    val body = measurable.measure(constraints.copy(minHeight = height, maxHeight = height))
    layout(body.width, body.height) { body.place(0, 0) }
}
