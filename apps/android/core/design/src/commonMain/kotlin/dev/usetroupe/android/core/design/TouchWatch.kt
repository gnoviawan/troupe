package dev.usetroupe.android.core.design

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.unit.IntSize

/**
 * Whether the system took the last touch away: the Home gesture, a call. Compose ends such a drag like
 * one that was held still and let go, so a drag that decides something asks here first.
 */
internal class TouchWatch {
    var taken = false
}

/** Keeps [watch] up to date. Goes after the modifier that drags, which hears of the end last then. */
internal fun Modifier.watchTouch(watch: TouchWatch): Modifier = this then TouchWatchElement(watch)

private data class TouchWatchElement(val watch: TouchWatch) : ModifierNodeElement<TouchWatchNode>() {
    override fun create() = TouchWatchNode(watch)

    override fun update(node: TouchWatchNode) {
        node.watch = watch
    }
}

private class TouchWatchNode(var watch: TouchWatch) : Modifier.Node(), PointerInputModifierNode {
    override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) {
        watch.taken = false
    }

    override fun onCancelPointerInput() {
        watch.taken = true
    }
}
