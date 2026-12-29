package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TouchWatch
import dev.usetroupe.android.core.design.watchTouch

/** How tall a [FramedSheet] is, and what stands in it. */
@Immutable
internal class SheetFrame(val height: (room: Dp, screen: Dp) -> Dp, val content: @Composable (bottom: Dp) -> Unit)

/**
 * A [TroupeMobileSheet] whose height does not follow its content, and that lays itself out: some of it scrolls,
 * the rest stands still. It opens, closes, follows the finger and sits on the keyboard like the other one, and a
 * pull on anything in it that has nothing to scroll closes it.
 *
 * @param height of the whole sheet, from the `room` over the keyboard and the height of the `screen`
 * @param content everything under the grab handle. It keeps `bottom` free under its last line, for the bar of a phone with gestures
 */
@Composable
fun FramedSheet(
    visible: Boolean,
    onDismissRequest: () -> Unit,
    height: (room: Dp, screen: Dp) -> Dp,
    modifier: Modifier = Modifier,
    content: @Composable (bottom: Dp) -> Unit,
) {
    val wanted = overlayVisible(visible)
    val wasOpen = rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(wanted) { if (!wanted) wasOpen.value = false }
    OverPage(wanted) { shown, onClosed ->
        OpenSheet(
            shown, wasOpen, onClosed, onDismissRequest,
            title = "", modifier, path = emptyList(), onBack = {}, bodyPadding = PaddingValues(0.dp), bodySpacing = 0.dp,
            tall = { true }, actions = {}, pinned = null, footer = null, content = {},
            frame = SheetFrame(height, content),
        )
    }
}

@Composable
internal fun FrameBody(frame: SheetFrame, touch: TouchWatch, modifier: Modifier) {
    val (buttons, bottom) = sheetBottom()
    // It scrolls nothing. What the lists in it leave of a drag goes on to the sheet.
    Box(modifier.fillMaxWidth().padding(bottom = buttons).scrollable(rememberScrollableState { 0f }, Orientation.Vertical).watchTouch(touch)) {
        SheetSurface { frame.content(bottom) }
    }
}
