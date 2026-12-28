package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ToastClock
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.TroupeToast
import kotlin.math.roundToInt

/** A short notice over the shell, with [undo] behind its Undo. */
@Immutable
data class ShellToast(
    /** A new id restarts the timer, so the same message shown twice stays for its full time. */
    val id: Long,
    val message: String,
    val error: Boolean,
    val undo: ShellEvent.UndoArchive? = null,
) {
    companion object {
        const val DURATION_MS: Long = ToastClock.SHOW_MS
    }
}

/** Where the lowest bar of each page on the screen begins: the composer, or the tab bar. Notices sit over it. */
@Stable
class ToastFloor {
    private val tops = mutableStateMapOf<Any, Float>()

    internal val top: Float? get() = tops.values.minOrNull()

    internal fun put(bar: Any, top: Float) {
        tops[bar] = top
    }

    internal fun remove(bar: Any) {
        tops.remove(bar)
    }
}

/** Given by whoever draws both the pages and [ShellOverlays]. */
val LocalToastFloor = staticCompositionLocalOf { ToastFloor() }

/** This is the lowest bar of its page: the shell's notices stay above it. */
fun Modifier.toastFloor(): Modifier = composed {
    val floor = LocalToastFloor.current
    val bar = remember { Any() }
    DisposableEffect(floor) { onDispose { floor.remove(bar) } }
    onGloballyPositioned { floor.put(bar, it.boundsInRoot().top) }
}

/** The shell's notice, 8dp over the page's lowest bar, or 44dp from the bottom of a page that has none. */
@Composable
fun BoxScope.ShellToastHost(toast: ShellToast?, onEvent: (ShellEvent) -> Unit) {
    val floor = LocalToastFloor.current
    val bottom = WindowInsets.navigationBars.union(WindowInsets.ime)
    TroupeToast(
        toast = toast?.let { ToastMessage(it.id, it.message, action = if (it.undo == null) null else "Undo", error = it.error) },
        onGone = { onEvent(ShellEvent.DismissToast) },
        onAction = { toast?.undo?.let(onEvent) },
        modifier = Modifier
            .align(Alignment.BottomCenter)
            .layout { measurable, constraints ->
                val body = measurable.measure(constraints)
                val top = floor.top?.takeIf { it > 0f && it <= constraints.maxHeight }
                val lift = if (top != null) constraints.maxHeight - top.roundToInt() + 8.dp.roundToPx() else bottom.getBottom(this) + 44.dp.roundToPx()
                layout(body.width, body.height + lift) { body.place(0, 0) }
            }
            .testTag("shell-toast"),
    )
}
