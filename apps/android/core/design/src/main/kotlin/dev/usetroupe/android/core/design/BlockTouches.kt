package dev.usetroupe.android.core.design

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput

/**
 * Swallows touches while [blocked] is true, before anything inside sees them. For what is on its way
 * out: a second tap on a leaving row or button would otherwise act twice. [key] restarts it when
 * [blocked] reads something new.
 */
fun Modifier.blockTouches(key: Any?, blocked: () -> Boolean): Modifier = pointerInput(key) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (blocked()) event.changes.forEach { it.consume() }
        }
    }
}
