package dev.usetroupe.android.core.design

import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import dev.usetroupe.android.core.design.sheet.ReportClosed
import dev.usetroupe.android.core.design.sheet.overlayVisible

private const val MENU_SCALE = 0.97f

/** The open and close of a menu or popover; see [rememberMenuMotion]. */
@Stable
class MenuMotion internal constructor(
    private val state: MutableTransitionState<Boolean>,
    private val fade: State<Float>,
    private val scale: State<Float>,
) {
    /** False once the menu has finished closing, when it can leave the composition. */
    val rendered: Boolean get() = state.currentState || state.targetState

    /** 0 hidden, 1 open. */
    val alpha: Float get() = fade.value

    /**
     * The menu's fade. Put it on a full-size layer round the card: a fading layer cuts off what is
     * drawn outside it, and the card's shadow would pop in at the end. A closing menu takes no taps.
     */
    fun Modifier.menuFade(): Modifier =
        blockTouches(state) { !state.targetState }.graphicsLayer { alpha = fade.value }

    /** The card's growth from [origin], the corner its trigger is at. */
    fun Modifier.menuScale(origin: TransformOrigin): Modifier = graphicsLayer {
        scaleX = scale.value
        scaleY = scale.value
        transformOrigin = origin
    }
}

/**
 * Menu and popover motion (`docs/design/motion.md`): fades and grows from 0.97 in 250ms, leaves with
 * a 150ms fade and no scale; under reduced motion only the 150ms fade plays. Turning back half way
 * continues from what is on screen. Inside a
 * [SheetHost][dev.usetroupe.android.core.design.sheet.SheetHost] it also leaves when the host's
 * state goes.
 */
@Composable
fun rememberMenuMotion(visible: Boolean): MenuMotion {
    val reduced = TroupeTheme.reducedMotion
    val state = remember { MutableTransitionState(false) }
    state.targetState = overlayVisible(visible)
    val transition = rememberTransition(state, label = "menu")
    val fade = transition.animateFloat(
        transitionSpec = {
            tween(if (targetState && !reduced) TroupeDurations.FAST else TroupeDurations.QUICK, easing = TroupeEasing.SmoothOut)
        },
        label = "menu-fade",
    ) { open -> if (open) 1f else 0f }
    val scale = transition.animateFloat(
        transitionSpec = {
            if (targetState) tween(TroupeDurations.FAST, easing = TroupeEasing.SmoothOut) else snap(TroupeDurations.QUICK)
        },
        label = "menu-scale",
    ) { open -> if (open || reduced) 1f else MENU_SCALE }
    ReportClosed(!state.currentState && !state.targetState)
    return remember(state, fade, scale) { MenuMotion(state, fade, scale) }
}
