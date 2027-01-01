package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalContext
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.RememberObserver
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.currentCompositeKeyHashCode
import androidx.compose.runtime.currentCompositionLocalContext
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics

/** What is open over one page, in the order it opened. Each window has a [focus] of its own, so that names the one it is drawn in. */
@Stable
private class OpenOverlays(val focus: FocusManager) {
    val list = mutableStateListOf<Overlay>()
}

/** How much of a page its sheets leave to see, for what dims the same page in a way of its own. */
@Stable
class PageScrims {
    private val scrims = mutableStateListOf<() -> Float>()

    /** 1 without a sheet. Read it while drawing: it changes on every frame of a sheet's move. */
    val left: Float get() = scrims.fold(1f) { left, scrim -> left * (1f - scrim()) }

    /** Counts [scrim], the part it takes away, as long as this is called. */
    @Composable
    internal fun Count(scrim: () -> Float) = DisposableEffect(this) {
        scrims += scrim
        onDispose { scrims -= scrim }
    }
}

val LocalPageScrims = staticCompositionLocalOf { PageScrims() }

private val LocalOpenOverlays = staticCompositionLocalOf<OpenOverlays?> { null }

/**
 * Something open over the page. It joins [all] as it is composed, so a sheet that a page left open is
 * there in the first frame when the page returns.
 */
@Stable
private class Overlay(private val all: OpenOverlays, val place: Any) : RememberObserver {
    var locals by mutableStateOf<CompositionLocalContext?>(null)
    var content by mutableStateOf<@Composable (wanted: Boolean) -> Unit>({})

    /** False once the place that asked for it has left the page. */
    var wanted by mutableStateOf(true)
        private set

    /** Its close has played. */
    var closed = false
        set(value) {
            field = value
            if (value && !wanted) remove()
        }

    init {
        all.list.add(this)
    }

    private fun remove() {
        all.list.remove(this)
    }

    override fun onRemembered() = Unit

    override fun onAbandoned() = remove()

    override fun onForgotten() {
        if (closed) remove() else wanted = false
    }
}

/**
 * Wraps a page, its header and tab bar included. A sheet, modal or viewer that opens anywhere in
 * [content] is drawn over the whole of it, the last one opened on top.
 */
@Composable
fun SheetLayer(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val focus = LocalFocusManager.current
    val overlays = remember(focus) { OpenOverlays(focus) }
    val scrims = remember { PageScrims() }
    Box(modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalOpenOverlays provides overlays, LocalPageScrims provides scrims) {
            Beneath(covered = { overlays.list.isNotEmpty() }, content)
        }
        DrawOverlays(overlays)
    }
}

@Composable
private fun DrawOverlays(overlays: OpenOverlays) {
    // A copy: one that is drawn here can open another.
    overlays.list.toList().forEach { overlay ->
        // By its place and not by the object, so what is saved in it is found again.
        key(overlay.place) {
            Beneath(covered = { overlays.list.lastOrNull() !== overlay }) { DrawOverlay(overlay) }
        }
    }
}

@Composable
private fun DrawOverlay(overlay: Overlay) {
    val locals = overlay.locals ?: return
    CompositionLocalProvider(locals) { overlay.content(overlay.wanted) }
}

/**
 * Draws [content] in the [SheetLayer] round it with the composition locals of this place, or in place
 * when there is none. A dialog has a window of its own, so what opens in one stays in it.
 */
@Composable
private fun InLayer(overlayClosed: Boolean, content: @Composable (wanted: Boolean, onClosed: () -> Unit) -> Unit) {
    val overlays = LocalOpenOverlays.current?.takeIf { it.focus === LocalFocusManager.current }
    if (overlays == null) {
        content(true) {}
        return
    }
    val place = currentCompositeKeyHashCode
    val overlay = remember(overlays) { Overlay(overlays, place) }
    SideEffect { overlay.closed = overlayClosed }
    overlay.locals = currentCompositionLocalContext
    overlay.content = { wanted -> content(wanted) { overlay.closed = true } }
}

/**
 * Draws [content] over the page while it is [shown], and after that until it calls `onClosed`: its close
 * has played. It plays also when the place that opened it leaves the page first.
 */
@Composable
internal fun OverPage(shown: Boolean, content: @Composable (shown: Boolean, onClosed: () -> Unit) -> Unit) {
    var closing by remember { mutableStateOf(false) }
    SideEffect { if (shown) closing = true }
    val present = shown || closing
    ReportClosed(!present)
    if (!present) return
    InLayer(overlayClosed = false) { wanted, onClosed ->
        content(shown && wanted) {
            closing = false
            onClosed()
        }
    }
}

/** Draws [content] over the page as long as this is called: a viewer that has its own motion. */
@Composable
fun OverPage(content: @Composable () -> Unit) = InLayer(overlayClosed = true) { _, _ -> content() }

/** On something that fills the page: a screen reader hears [title] and is not led to what lies beneath. */
fun Modifier.coversPage(title: String): Modifier = semantics {
    isTraversalGroup = true
    if (title.isNotEmpty()) paneTitle = title
}
