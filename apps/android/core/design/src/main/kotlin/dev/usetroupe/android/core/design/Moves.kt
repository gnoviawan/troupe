package dev.usetroupe.android.core.design

import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.AnimationState
import androidx.compose.animation.core.AnimationVector
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.TwoWayConverter
import androidx.compose.animation.core.VectorizedFiniteAnimationSpec
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.animateTo
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize

/**
 * The moves of a phone page (`docs/design/motion.md`). A move shows where a thing went. With [reduced]
 * every one of them is instant. Read it as `TroupeTheme.motion`.
 */
@Immutable
class TroupeMotion private constructor(val reduced: Boolean) {
    /** What the finger let go of. Give it the finger's speed; the function [letGo] plays it. */
    fun <T> letGo(threshold: T? = null): FiniteAnimationSpec<T> = orSnap(spring(1f, LET_GO_STIFFNESS, threshold))

    /** A thing finds a new place on the page. Looks done after 350ms. */
    fun <T> travel(threshold: T? = null): FiniteAnimationSpec<T> = orSnap(spring(1f, TRAVEL_STIFFNESS, threshold))

    /** A page, or a task that comes up over one. */
    fun <T> page(opening: Boolean): FiniteAnimationSpec<T> =
        orSnap(tween(if (opening) TroupeDurations.PAGE_IN else TroupeDurations.PAGE_OUT, easing = TroupeEasing.Drawer))

    /** A sheet, and a page inside one. */
    fun <T> sheet(opening: Boolean): FiniteAnimationSpec<T> =
        orSnap(tween(if (opening) TroupeDurations.SHEET_OPEN else TroupeDurations.SHEET_CLOSE, easing = TroupeEasing.Drawer))

    /** A card that gets taller, or shorter. [Modifier.cardHeight] uses it. */
    fun <T> card(taller: Boolean): FiniteAnimationSpec<T> =
        orSnap(tween(if (taller) TroupeDurations.CARD_OPEN else TroupeDurations.CARD_CLOSE, easing = TroupeEasing.Drawer))

    /** The opacity of a part that comes in or leaves where it stands. */
    fun part(appearing: Boolean): FiniteAnimationSpec<Float> =
        orSnap(tween(if (appearing) TroupeDurations.PART_IN else TroupeDurations.PART_OUT, easing = TroupeEasing.Out))

    /** [part] for `AnimatedVisibility` and `AnimatedContent`. */
    val partIn: EnterTransition = if (reduced) EnterTransition.None else fadeIn(part(appearing = true))
    val partOut: ExitTransition = if (reduced) ExitTransition.None else fadeOut(part(appearing = false))

    private fun <T> orSnap(spec: FiniteAnimationSpec<T>): FiniteAnimationSpec<T> = if (reduced) snap() else spec

    companion object {
        const val LET_GO_STIFFNESS = 600f
        const val TRAVEL_STIFFNESS = 320f

        private val Full = TroupeMotion(reduced = false)
        private val Instant = TroupeMotion(reduced = true)

        fun of(reduced: Boolean): TroupeMotion = if (reduced) Instant else Full
    }
}

/**
 * Goes on from where the finger let go, at the finger's [velocity], and lands on [to] without going past
 * it. For a thing that leaves, [past] aims that much further, so it does not brake at the edge, and the
 * move ends as soon as it is out. Cancel the job to catch it again: the last [onMove] is where it is.
 */
suspend fun letGo(from: Float, to: Float, velocity: Float, motion: TroupeMotion, past: Float = 0f, onMove: (Float) -> Unit) {
    if (motion.reduced) {
        onMove(to)
        return
    }
    val down = to < from
    AnimationState(from, velocity).animateTo(if (down) to - past else to + past, motion.letGo(threshold = 0.5f)) {
        val there = if (down) value <= to else value >= to
        onMove(if (there) to else value)
        if (there) cancelAnimation()
    }
}

/** A row or section that finds its new place when the list around it changes. Give the item a stable key. */
@Composable
fun LazyItemScope.travelItem(): Modifier {
    val motion = TroupeTheme.motion
    if (motion.reduced) return Modifier
    return Modifier.animateItem(
        fadeInSpec = motion.part(appearing = true),
        placementSpec = motion.travel(IntOffset.VisibilityThreshold),
        fadeOutSpec = motion.part(appearing = false),
    )
}

/**
 * The height follows the content: 250ms when it grows, 200ms when it shrinks. It clips to the moving
 * height, so it goes inside a shadow: `Modifier.raised(shape).cardHeight()`. A [RaisedCard] has
 * `animateHeight` for it.
 */
fun Modifier.cardHeight(): Modifier = composed {
    val motion = TroupeTheme.motion
    if (motion.reduced) Modifier else Modifier.animateContentSize(CardHeight)
}

private val CardHeight = ByDirection(
    taller = TroupeMotion.of(reduced = false).card(taller = true),
    shorter = TroupeMotion.of(reduced = false).card(taller = false),
)

private class ByDirection(
    private val taller: FiniteAnimationSpec<IntSize>,
    private val shorter: FiniteAnimationSpec<IntSize>,
) : FiniteAnimationSpec<IntSize> {
    override fun <V : AnimationVector> vectorize(converter: TwoWayConverter<IntSize, V>): VectorizedFiniteAnimationSpec<V> {
        val up = taller.vectorize(converter)
        val down = shorter.vectorize(converter)
        fun pick(from: V, to: V) =
            if (converter.convertFromVector(to).height >= converter.convertFromVector(from).height) up else down
        return object : VectorizedFiniteAnimationSpec<V> {
            override fun getValueFromNanos(playTimeNanos: Long, initialValue: V, targetValue: V, initialVelocity: V): V =
                pick(initialValue, targetValue).getValueFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)

            override fun getVelocityFromNanos(playTimeNanos: Long, initialValue: V, targetValue: V, initialVelocity: V): V =
                pick(initialValue, targetValue).getVelocityFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)

            override fun getDurationNanos(initialValue: V, targetValue: V, initialVelocity: V): Long =
                pick(initialValue, targetValue).getDurationNanos(initialValue, targetValue, initialVelocity)
        }
    }
}

/** The phone ticks for three things only. A hold through `combinedClickable` or [ListRow] ticks by itself. */
fun HapticFeedback.hold() = performHapticFeedback(HapticFeedbackType.LongPress)

/** The point of a swipe from which letting go does something. */
fun HapticFeedback.swipePoint() = performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)

/** Allow, Reject and Answer. */
fun HapticFeedback.answer() = performHapticFeedback(HapticFeedbackType.Confirm)
