package dev.usetroupe.android.core.design.sheet

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue

/** What an overlay learns from the [SheetHost] it is drawn in. */
internal class SheetPresence(val open: Boolean, val onClosed: () -> Unit)

private val Unhosted = SheetPresence(open = true, onClosed = {})

internal val LocalSheetPresence = compositionLocalOf { Unhosted }

/** An overlay's own content: a confirm inside a sheet must not answer for the sheet's host. */
@Composable
internal fun OverlayContent(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalSheetPresence provides Unhosted, content = content)
}

/**
 * Draws the sheet, modal or menu that [state] asks for. When [state] goes back to null the last one
 * stays until its close has played, so an overlay whose state is simply dropped still leaves the
 * way it came instead of vanishing.
 */
@Composable
fun <T : Any> SheetHost(state: T?, content: @Composable (T) -> Unit) {
    var last by remember { mutableStateOf<T?>(null) }
    SideEffect { if (state != null) last = state }
    val shown = state ?: last ?: return
    val open = state != null
    val presence = remember(open) { SheetPresence(open) { last = null } }
    CompositionLocalProvider(LocalSheetPresence provides presence) { content(shown) }
}

/** Whether the overlay should show: its own [visible], while the [SheetHost] round it still wants it. */
@Composable
internal fun overlayVisible(visible: Boolean): Boolean = visible && LocalSheetPresence.current.open

/** Tells the [SheetHost] that the overlay's close has played, so it can drop it. */
@Composable
internal fun ReportClosed(closed: Boolean) {
    val presence = LocalSheetPresence.current
    LaunchedEffect(closed, presence) {
        if (closed && !presence.open) presence.onClosed()
    }
}
