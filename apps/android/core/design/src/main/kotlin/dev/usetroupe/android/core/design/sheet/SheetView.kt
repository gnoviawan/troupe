package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.LocalButtonOutset
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.TouchWatch
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.softEdges
import dev.usetroupe.android.core.design.watchTouch

/** The least a list is given to scroll in. */
private val LeastList = 120.dp

/**
 * One view of a sheet: [pinned], then the part that scrolls and fades under it, then [footer]. Where
 * [pinned] would leave the list less than [LeastList], a phone on its side or words at twice the size,
 * the two scroll as one.
 */
@Composable
internal fun SheetView(
    route: String?,
    padding: PaddingValues,
    spacing: Dp,
    bottom: Dp,
    tall: (route: String?) -> Boolean,
    tallHeight: SheetHeight,
    /** How much a [SheetHeight.Frame] is under the most a sheet may take. */
    spare: Dp,
    pinned: (@Composable (route: String?) -> Unit)?,
    footer: (@Composable (route: String?) -> Unit)?,
    touch: TouchWatch,
    content: @Composable ColumnScope.(route: String?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val fills = tall(route)
    val scroll = rememberScrollState()
    val together = rememberScrollState()
    var room by remember { mutableIntStateOf(Int.MAX_VALUE) }
    var pinnedHeight by remember { mutableIntStateOf(0) }
    val least = with(LocalDensity.current) { LeastList.roundToPx() }
    val tight by remember(least) { derivedStateOf { room - pinnedHeight < least } }
    val asOne = pinned != null && tight
    val height = when {
        !fills -> Modifier
        tallHeight is SheetHeight.Frame -> Modifier.fillHeightBut(spare, needs = tallHeight.needs + bottom)
        else -> Modifier.fillMaxHeight()
    }
    Column(height.fillMaxWidth().then(modifier)) {
        // The same two parts either way, only their modifiers differ: a field in [pinned] keeps its focus
        // when the keyboard takes the room.
        Column(
            Modifier
                .weight(1f, fill = fills)
                .fillMaxWidth()
                .layout { measurable, constraints ->
                    room = constraints.maxHeight
                    measurable.measure(constraints).let { layout(it.width, it.height) { it.place(0, 0) } }
                }
                .then(if (asOne) Modifier.softEdges(together).verticalScroll(together) else Modifier),
        ) {
            if (pinned != null) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .onSizeChanged { pinnedHeight = it.height }
                        // It scrolls nothing. The drag only goes on to the sheet, which closes on it as from the list.
                        .then(if (asOne) Modifier else Modifier.scrollable(rememberScrollableState { 0f }, Orientation.Vertical))
                        .watchTouch(touch),
                ) {
                    SheetSurface { pinned(route) }
                }
            }
            Column(
                Modifier
                    .then(if (asOne) Modifier else Modifier.weight(1f, fill = fills))
                    .fillMaxWidth()
                    .then(if (asOne) Modifier else Modifier.softEdges(scroll).verticalScroll(scroll))
                    .watchTouch(touch)
                    .padding(padding)
                    .padding(bottom = if (footer == null) bottom else 0.dp),
                verticalArrangement = Arrangement.spacedBy(spacing),
            ) {
                SheetSurface { content(route) }
            }
        }
        if (footer != null) {
            Box(Modifier.fillMaxWidth().watchTouch(touch).padding(start = 20.dp, top = 10.dp, end = 20.dp, bottom = bottom)) {
                SheetSurface { footer(route) }
            }
        }
    }
}

/** What is in a sheet starts and ends at the edges of the sheet, also when a card opened it. */
@Composable
internal fun SheetSurface(content: @Composable () -> Unit) = OverlayContent {
    CompositionLocalProvider(
        LocalTextEdge provides TroupeLayout.SheetInset,
        LocalRowEnd provides TroupeLayout.RowEnd,
        LocalButtonOutset provides 0.dp,
        content = content,
    )
}
