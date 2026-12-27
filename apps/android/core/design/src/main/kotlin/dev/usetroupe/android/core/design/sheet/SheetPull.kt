package dev.usetroupe.android.core.design.sheet

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChangeIgnoreConsumed
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.unit.Velocity
import dev.usetroupe.android.core.design.TouchWatch
import dev.usetroupe.android.core.design.TroupeMotion
import dev.usetroupe.android.core.design.letGo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** An owner that was asked to close the sheet and still shows it after this keeps it: it comes back. */
private const val KEPT_AFTER_MS = 300L

/**
 * Where the finger has pulled the sheet, and what happens when it lets go. The header pulls through
 * [pullToClose]; the body through this [NestedScrollConnection], once it is at its top.
 */
@Stable
internal class SheetPull(private val scope: CoroutineScope) : NestedScrollConnection {
    var density = 1f
    var motion = TroupeMotion.of(reduced = false)
    var shown = false
    var onDismiss: () -> Unit = {}

    var offsetPx by mutableFloatStateOf(0f)
        private set
    var heightPx by mutableFloatStateOf(0f)

    /** The touch on the body. */
    val touch = TouchWatch()

    private var move: Job? = null

    /** Pulled off the screen. Its owner hears of it then, not before, so a sheet caught on the way is still open. */
    var out = false
        private set

    /** Catches the sheet where it is. True when it was still moving. */
    fun grab(): Boolean {
        val moving = move?.isActive == true
        move?.cancel()
        move = null
        out = false
        return moving
    }

    /** Catches it and takes over what it was pulled by. */
    fun take(): Float {
        grab()
        return offsetPx.also { offsetPx = 0f }
    }

    /** Puts the sheet under a finger that is [rawPx] away from where it would rest. */
    fun follow(rawPx: Float) {
        offsetPx = SheetDrag.offsetFor(rawPx / density) * density
    }

    fun release(velocityPx: Float, cancelled: Boolean, flickFromDp: Float = 0f) {
        grab()
        // Closed by its owner under the finger: that close carries it out from here.
        if (!shown) return
        val leaves = SheetDrag.shouldDismiss(offsetPx / density, heightPx / density, velocityPx / density, cancelled, flickFromDp)
        // A sheet that comes back up does not first go on down.
        val back = if (leaves || (offsetPx > 0f && velocityPx > 0f)) 0f else velocityPx
        move = scope.launch {
            if (leaves) {
                letGo(offsetPx, heightPx, velocityPx, motion) { offsetPx = it }
                if (!shown) return@launch
                out = true
                onDismiss()
                delay(KEPT_AFTER_MS)
                if (!shown) return@launch
                out = false
            }
            letGo(offsetPx, 0f, back, motion) { offsetPx = it }
        }
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput || offsetPx <= 0f || available.y >= 0f) return Offset.Zero
        grab()
        val used = available.y.coerceAtLeast(-offsetPx)
        offsetPx += used
        return Offset(0f, used)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput || available.y <= 0f) return Offset.Zero
        grab()
        offsetPx += available.y
        return Offset(0f, available.y)
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (offsetPx <= 0f) return Velocity.Zero
        release(available.y, cancelled = touch.taken, flickFromDp = SheetDrag.BODY_FLICK_FROM_DP)
        return available
    }
}

/** Pulls the sheet by what this is on: 4dp slop, so a tap on Back or the handle stays a tap. */
internal fun Modifier.pullToClose(pull: SheetPull): Modifier = pointerInput(pull) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        // Catching the sheet on its way goes on from where it is.
        var dragging = pull.grab()
        val from = SheetDrag.rawFor(pull.offsetPx / density) * density
        val speed = VelocityTracker()
        speed.addPointerInputChange(down)
        var total = 0f
        var released = false
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
            speed.addPointerInputChange(change)
            if (change.changedToUpIgnoreConsumed()) {
                // A touch the system takes away ends as one that is up and already consumed.
                released = !change.isConsumed
                if (dragging) change.consume()
                break
            }
            if (!change.pressed) break
            total += change.positionChangeIgnoreConsumed().y
            if (!dragging && !SheetDrag.passedSlop(total / density)) continue
            dragging = true
            change.consume()
            pull.follow(from + total)
        }
        if (dragging) pull.release(if (released) speed.calculateVelocity().y else 0f, cancelled = !released)
    }
}
