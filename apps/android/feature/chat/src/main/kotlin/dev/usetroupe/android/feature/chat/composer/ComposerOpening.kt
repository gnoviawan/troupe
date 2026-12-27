package dev.usetroupe.android.feature.chat.composer

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import dev.usetroupe.android.core.design.TroupeMotion
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Whether the composer is its one line or the open card, and how far it is between the two. It moves
 * with the keyboard, not on a clock of its own, so the card and the keyboard are one move. When no
 * keyboard comes (a hardware one, dictation) the design kit's card move takes over.
 */
@Stable
class ComposerOpening internal constructor(
    private val keyboard: Keyboard,
    private val motion: () -> TroupeMotion,
    private val release: () -> Unit,
    open: Boolean = false,
) {
    var isOpen by mutableStateOf(open)
        private set

    private val clock = Animatable(if (open) 1f else 0f)
    private var ride by mutableStateOf<Ride?>(null)
    private var turns by mutableIntStateOf(0)
    private val parts = mutableMapOf<String, LayoutCoordinates>()
    private var behind: LayoutCoordinates? = null

    /** 0 is the line, 1 the open card. Read it while measuring or drawing: it changes on every frame of a move. */
    val progress: Float
        get() {
            val goal = if (isOpen) 1f else 0f
            if (motion().reduced) return goal
            val ride = ride ?: return clock.value
            return lerp(ride.from, goal, ride.done(keyboard))
        }

    fun open() = turn(true)

    /** Back to the line. The draft stays, the keyboard leaves. */
    fun close() {
        if (!isOpen) return
        turn(false)
        release()
    }

    private fun turn(to: Boolean) {
        if (isOpen == to) return
        val from = progress
        isOpen = to
        ride = Ride(from, keyboard.bottom(), up = to)
        turns++
    }

    /** Ends each ride: at its goal, or on the clock from where it is when the keyboard is not going the same way. */
    internal suspend fun play() = snapshotFlow { turns }.collectLatest {
        val current = ride ?: return@collectLatest
        if (!motion().reduced && !keyboard.isAlready(isOpen)) {
            val moving = withTimeoutOrNull(KEYBOARD_STARTS_IN) { snapshotFlow { current.follows(keyboard) }.first { it } }
            if (moving != null) snapshotFlow { current.done(keyboard) >= 1f || !current.follows(keyboard) }.first { it }
        }
        clock.snapTo(progress)
        ride = null
        clock.animateTo(if (isOpen) 1f else 0f, motion().card(taller = isOpen))
    }

    /** Suspends until a keyboard that was up starts to leave. */
    internal suspend fun keyboardLeaves() {
        snapshotFlow { keyboard.target() > 0 }.dropWhile { !it }.first { !it }
    }

    /** What a tap does not close: the card, and the menu and banner over it. */
    internal fun Modifier.composerPart(name: String): Modifier = onGloballyPositioned { parts[name] = it }

    private fun isOutside(at: Offset): Boolean {
        val root = behind?.takeIf { it.isAttached }?.localToRoot(at) ?: return false
        val own = parts.values.filter { it.isAttached }.map { it.boundsInRoot() }
        return own.isNotEmpty() && root.y < own.maxOf { it.bottom } && own.none { root in it }
    }

    /**
     * A tap over the open composer closes it. With [take] the press goes nowhere else (Home's list is
     * dimmed then); without it the thing under the finger answers too, and a scroll scrolls.
     */
    internal fun Modifier.closes(take: Boolean): Modifier = onGloballyPositioned { behind = it }.pointerInput(this@ComposerOpening, take) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            if (!isOpen || !isOutside(down.position)) return@awaitEachGesture
            if (take) down.consume()
            var tap = true
            while (true) {
                val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: return@awaitEachGesture
                if (take) change.consume()
                if ((change.position - down.position).getDistance() > viewConfiguration.touchSlop) tap = false
                if (change.uptimeMillis - down.uptimeMillis > viewConfiguration.longPressTimeoutMillis) tap = false
                if (!change.pressed) break
            }
            if (tap) close()
        }
    }

    /** One way of a move, from [from] with the keyboard at [start]. It never runs back on itself. */
    private class Ride(val from: Float, private val start: Int, private val up: Boolean) {
        private var reached = 0f

        fun follows(keyboard: Keyboard): Boolean = if (up) keyboard.target() > start else keyboard.target() < start

        fun done(keyboard: Keyboard): Float {
            if (follows(keyboard)) {
                val part = (keyboard.bottom() - start).toFloat() / (keyboard.target() - start)
                reached = maxOf(reached, part.coerceIn(0f, 1f))
            }
            return reached
        }
    }

    private companion object {
        /** A keyboard that comes starts to move within this. */
        const val KEYBOARD_STARTS_IN = 250L
    }
}

/** The keyboard's height now, and the height it is moving to, in pixels from the bottom of the window. */
internal class Keyboard(val bottom: () -> Int, val target: () -> Int) {
    fun isAlready(up: Boolean): Boolean = bottom() == target() && (target() > 0) == up
}

/** @param open the composer is open from the start, without its keyboard */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun rememberComposerOpening(open: Boolean = false): ComposerOpening {
    // One holder for the life of the page: another text size or theme leaves the card as it is.
    val density by rememberUpdatedState(LocalDensity.current)
    val now by rememberUpdatedState(WindowInsets.ime)
    val goal by rememberUpdatedState(WindowInsets.imeAnimationTarget)
    val focus by rememberUpdatedState(LocalFocusManager.current)
    val controller by rememberUpdatedState(LocalSoftwareKeyboardController.current)
    val motion by rememberUpdatedState(TroupeTheme.motion)
    val opening = remember {
        ComposerOpening(
            keyboard = Keyboard({ now.getBottom(density) }, { goal.getBottom(density) }),
            motion = { motion },
            release = {
                focus.clearFocus()
                controller?.hide()
            },
            open = open,
        )
    }
    LaunchedEffect(opening) { opening.play() }
    return opening
}

/** For the page over the composer: a tap on it closes the open composer. See [ComposerOpening.closes]. */
fun Modifier.closesComposer(opening: ComposerOpening, take: Boolean): Modifier = with(opening) { closes(take) }

/**
 * The page over Home's composer: it fades into [ground] over the last 32dp, and leaves 32% of itself
 * while the composer is open. Drawn from the composer, which is over the page and under its own card.
 */
internal fun Modifier.dimsThePage(opening: ComposerOpening, ground: Color): Modifier = drawBehind {
    val fade = 32.dp.toPx()
    drawRect(Brush.verticalGradient(listOf(ground.copy(alpha = 0f), ground), startY = -fade, endY = 0f), Offset(0f, -fade), Size(size.width, fade))
    val open = opening.progress
    if (open > 0f) drawRect(ground, Offset(0f, -OVER_ANY_PAGE), Size(size.width, OVER_ANY_PAGE + size.height), alpha = open * (1f - DIMMED))
}

private const val DIMMED = 0.32f
private const val OVER_ANY_PAGE = 20_000f
