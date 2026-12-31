package dev.usetroupe.android.core.design

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics

/**
 * Swallows touches while [blocked] is true, before anything inside sees them. A second tap on a row
 * of a screen on its way out would otherwise act twice. [key] restarts it when [blocked] reads
 * something new.
 */
fun Modifier.blockTouches(key: Any?, blocked: () -> Boolean): Modifier = pointerInput(key) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (blocked()) event.changes.forEach { it.consume() }
        }
    }
}

/**
 * An overlay that is closing: still on screen, but neither a touch nor a screen reader can press what
 * is in it. A Delete dialog that was cancelled must not delete on its way out.
 */
internal fun Modifier.inertWhile(closing: Boolean): Modifier =
    if (closing) clearAndSetSemantics {}.blockTouches(Unit) { true } else this
