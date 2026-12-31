package dev.usetroupe.android.core.design

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlin.math.max
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** When a swiped row leaves, as pure functions in dp and dp/s. Minus is the way out. */
object SwipeRules {
    /** From here on letting go does it. The phone ticks and the word lights up. */
    const val POINT_DP = 96f

    /** A flick does it sooner, once the row has clearly moved. */
    const val FLICK_DP_PER_S = 500f
    const val FLICK_FROM_DP = 24f

    /** Past the point, but on the way back this fast: it stays. */
    const val TURN_BACK_DP_PER_S = 200f

    /** The other way the row resists. */
    const val RESIST = 0.12f

    fun offsetFor(rawDp: Float): Float = if (rawDp <= 0f) rawDp else rawDp * RESIST

    fun rawFor(offsetDp: Float): Float = if (offsetDp <= 0f) offsetDp else offsetDp / RESIST

    fun pastPoint(offsetDp: Float): Boolean = offsetDp < -POINT_DP

    fun leaves(offsetDp: Float, velocityDpPerS: Float): Boolean =
        (pastPoint(offsetDp) && velocityDpPerS < TURN_BACK_DP_PER_S) ||
            (offsetDp < -FLICK_FROM_DP && velocityDpPerS < -FLICK_DP_PER_S)

    /** How far past the edge a leaving row aims, so it does not brake there. */
    fun past(widthDp: Float): Float = max(90f, widthDp * 0.3f)
}

/** A row that was told to go and is still there after this, comes back. */
private const val STILL_THERE_MS = 600L

/**
 * Swipe a row away towards the start, with [label] and [icon] under it ("Archive"). It follows the
 * finger; past 96dp or on a flick it leaves at the finger's speed and calls [onGone] when it is out,
 * so the list can close up at once. Else it comes back, and it can be caught again on the way. A screen
 * reader gets [label] as an action of the row, so put this on the row itself: `ListRow(modifier = ...)`.
 *
 * Remove the item in [onGone] and offer Undo in a [TroupeToast]. When the item stays, the row returns.
 * A lazy list needs a stable `key` for each item, or the next row takes over the place of the one that left.
 */
fun Modifier.swipeAway(label: String, icon: ImageVector, onGone: () -> Unit, enabled: Boolean = true): Modifier = composed {
    if (!enabled) return@composed Modifier
    val colors = TroupeTheme.colors
    val motion = TroupeTheme.motion
    val density = LocalDensity.current.density
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val gone by rememberUpdatedState(onGone)
    // The way out is to the start: left, or right in a right-to-left language.
    val out = if (LocalLayoutDirection.current == LayoutDirection.Ltr) 1f else -1f

    var x by remember { mutableFloatStateOf(0f) }
    var raw by remember { mutableFloatStateOf(0f) }
    var width by remember { mutableFloatStateOf(0f) }
    var armed by remember { mutableStateOf(false) }
    var move by remember { mutableStateOf<Job?>(null) }
    var told by remember { mutableStateOf(false) }
    val touch = remember { TouchWatch() }
    val lit = animateFloatAsState(if (armed) 1f else 0f, motion.part(appearing = true), label = "swipe-lit")

    val word = rememberTextMeasurer().measure(label, TroupeTheme.typography.control)
    val glyph = rememberVectorPainter(icon)

    semantics {
        customActions = listOf(CustomAccessibilityAction(label) { gone(); true })
    }
        .onSizeChanged { width = it.width.toFloat() }
        .draggable(
            state = rememberDraggableState { delta ->
                raw += delta * out
                x = SwipeRules.offsetFor(raw)
                val past = SwipeRules.pastPoint(x / density)
                if (past && !armed) haptics.swipePoint()
                armed = past
            },
            orientation = Orientation.Horizontal,
            onDragStarted = {
                move?.cancel()
                raw = SwipeRules.rawFor(x)
            },
            onDragStopped = { velocity ->
                val speed = velocity * out
                val leaves = !touch.taken && !told && SwipeRules.leaves(x / density, speed / density)
                move = scope.launch {
                    if (leaves) {
                        letGo(x, -width, speed, motion, past = SwipeRules.past(width / density) * density) { x = it }
                        told = true
                        gone()
                        delay(STILL_THERE_MS)
                    }
                    armed = false
                    letGo(x, 0f, if (leaves) 0f else speed, motion) { x = it }
                    told = false
                }
            },
        )
        .watchTouch(touch)
        .drawWithContent {
            if (x == 0f) {
                drawContent()
                return@drawWithContent
            }
            drawRect(colors.muted)
            val gap = 8.dp.toPx()
            val side = 20.dp.toPx()
            val total = side + gap + word.size.width
            val left = if (out > 0f) size.width - 26.dp.toPx() - total else 26.dp.toPx()
            val tint = lerp(colors.mutedForeground, colors.foreground, lit.value)
            val grown = 0.94f + 0.06f * lit.value
            scale(grown, pivot = Offset(left + total / 2f, size.height / 2f)) {
                val iconLeft = if (out > 0f) left else left + word.size.width + gap
                translate(iconLeft, (size.height - side) / 2f) {
                    with(glyph) { draw(Size(side, side), colorFilter = ColorFilter.tint(tint)) }
                }
                drawText(word, tint, Offset(if (out > 0f) left + side + gap else left, (size.height - word.size.height) / 2f))
            }
            clipRect {
                translate(left = x * out) {
                    drawRect(colors.background)
                    this@drawWithContent.drawContent()
                }
            }
        }
}
