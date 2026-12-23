package dev.usetroupe.android.nav

import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.animation.unveilIn
import androidx.compose.animation.veilOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.runtime.NavEntryDecorator
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.scene.Scene
import androidx.navigation3.ui.LocalNavAnimatedContentScope
import androidx.navigationevent.NavigationEvent
import dev.usetroupe.android.core.design.LocalScreenSliding
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.blockTouches

/** How one screen gives way to the next (`docs/design/motion.md`, "Phone screens"). */
internal enum class NavMove {
    /** A tab, or a screen that swaps in place: Previous and Next on a diff, New chat turning into its chat. */
    Instant,

    /** Search, boot and the sign-in gate. */
    Fade,

    /** A detail over what opened it. */
    Push,
    Pop,

    /** New chat: a task, so it comes up over the page and goes back down. */
    TaskUp,
    TaskDown,
}

/** The move between two back stacks. Every screen change in the app asks this one function. */
internal fun navMove(from: List<Route>, to: List<Route>): NavMove {
    val leaving = from.lastOrNull()
    val arriving = to.lastOrNull()
    return when {
        leaving == null || arriving == null || from == to -> NavMove.Instant
        from.startsWith(to) -> when (leaving) {
            is Route.Launcher -> NavMove.TaskDown
            Route.Search, Route.FileSearch -> NavMove.Fade
            else -> NavMove.Pop
        }
        arriving is Route.Launcher && leaving !is Route.Launcher -> NavMove.TaskUp
        to.startsWith(from) -> if (arriving == Route.Search || arriving == Route.FileSearch) NavMove.Fade else NavMove.Push
        from.first() != to.first() ->
            if (from.first() is Route.TabRoot && to.first() is Route.TabRoot) NavMove.Instant else NavMove.Fade
        leaving is Route.Launcher || leaving::class == arriving::class -> NavMove.Instant
        else -> NavMove.Push
    }
}

private fun List<Route>.startsWith(prefix: List<Route>): Boolean = size >= prefix.size && subList(0, prefix.size) == prefix

/**
 * The side a pushed page lives on: 1 is right, -1 left. A swipe carries the page the way the finger
 * goes, whichever edge it starts at; a button uses the reading direction.
 */
internal fun pageSide(rtl: Boolean, swipeEdge: Int = NavigationEvent.EDGE_NONE): Int = when (swipeEdge) {
    NavigationEvent.EDGE_LEFT -> 1
    NavigationEvent.EDGE_RIGHT -> -1
    else -> if (rtl) -1 else 1
}

/**
 * The curve of a back swipe. NavDisplay seeks the transition to the gesture's progress, so any
 * eased curve would run ahead of the finger: the page tracks it linearly. NavDisplay then finishes
 * the transition at a constant rate, so the way out from the release point is eased here.
 */
internal class SwipeEasing : Easing {
    private var tracked = 0f
    private var releasedAt: Float? = null

    fun track() {
        tracked = 0f
        releasedAt = null
    }

    fun release() {
        if (releasedAt == null) releasedAt = tracked
    }

    override fun transform(fraction: Float): Float {
        val from = releasedAt
        if (from == null) {
            tracked = fraction
            return fraction
        }
        if (fraction <= from || from >= 1f) return fraction
        return from + (1f - from) * TroupeEasing.Drawer.transform((fraction - from) / (1f - from))
    }
}

/** Keeps a screen opaque until the transition ends. */
private val Hold = Easing { fraction -> if (fraction < 1f) 0f else 1f }

private const val BENEATH_SHIFT = 0.25f
private const val BENEATH_DIM = 0.25f

/** The screen transitions of [NavDisplay][androidx.navigation3.ui.NavDisplay], all chosen by [navMove]. */
internal class NavMotion(private val reduced: Boolean, private val rtl: Boolean, overlay: Color) {
    private val dim = overlay.copy(alpha = BENEATH_DIM)
    private val swipe = SwipeEasing()

    val change: AnimatedContentTransitionScope<Scene<Route>>.() -> ContentTransform = {
        transform(moveOf(this), pageSide(rtl), TroupeEasing.Drawer)
    }

    /**
     * Android 16 also sends the back button through here, from no edge. It plays the plain back
     * transition; a swipe makes every page follow the finger, Search included.
     */
    val swipeBack: AnimatedContentTransitionScope<Scene<Route>>.(Int) -> ContentTransform = { edge ->
        swipe.track()
        val move = moveOf(this)
        val button = edge != NavigationEvent.EDGE_LEFT && edge != NavigationEvent.EDGE_RIGHT
        when {
            // Nothing slides, so the page stays until the swipe is let go.
            reduced -> EnterTransition.None togetherWith fadeOut(tween(TroupeDurations.PAGE_OUT, easing = Hold))
            move == NavMove.Fade && !button -> transform(NavMove.Pop, pageSide(rtl, edge), swipe)
            else -> transform(move, pageSide(rtl, edge), swipe)
        }
    }

    /** Call when back is done: a swipe in flight eases out from where the finger left it. */
    fun onBack() = swipe.release()

    private fun moveOf(scope: AnimatedContentTransitionScope<Scene<Route>>): NavMove =
        if (reduced) NavMove.Instant else navMove(scope.initialState.stack(), scope.targetState.stack())

    private fun AnimatedContentTransitionScope<Scene<Route>>.transform(move: NavMove, side: Int, easing: Easing): ContentTransform {
        fun <T> open(): FiniteAnimationSpec<T> = tween(TroupeDurations.PAGE_IN, easing = easing)
        fun <T> close(): FiniteAnimationSpec<T> = tween(TroupeDurations.PAGE_OUT, easing = easing)
        fun beneath(width: Int) = -side * (width * BENEATH_SHIFT).toInt()
        return when (move) {
            NavMove.Instant -> EnterTransition.None togetherWith ExitTransition.None
            // One screen fades over the other, which stays opaque, so the page never dips.
            NavMove.Fade ->
                if (targetState.stack().size < initialState.stack().size) {
                    EnterTransition.None togetherWith fadeOut(tween(TroupeDurations.PAGE_FADE, easing = TroupeEasing.Out))
                } else {
                    fadeIn(tween(TroupeDurations.PAGE_FADE, easing = TroupeEasing.Out)) togetherWith
                        fadeOut(tween(TroupeDurations.PAGE_FADE, easing = Hold))
                }
            NavMove.Push -> slideInHorizontally(open()) { side * it } togetherWith
                (slideOutHorizontally(open()) { beneath(it) } + veilOut(open(), dim))
            NavMove.Pop -> (slideInHorizontally(close()) { beneath(it) } + unveilIn(close(), dim)) togetherWith
                slideOutHorizontally(close()) { side * it }
            NavMove.TaskUp -> slideInVertically(open()) { it } togetherWith veilOut(open(), dim)
            NavMove.TaskDown -> unveilIn(close(), dim) togetherWith slideOutVertically(close()) { it }
        }
    }
}

@Composable
internal fun rememberNavMotion(): NavMotion {
    val reduced = TroupeTheme.reducedMotion
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val overlay = TroupeTheme.colors.overlay
    return remember(reduced, rtl, overlay) { NavMotion(reduced, rtl, overlay) }
}

private const val ROUTE = "route"

/** NavEntry hides its key, so each entry carries its route for [navMove]. */
internal fun routeEntry(route: Route, content: @Composable (Route) -> Unit): NavEntry<Route> =
    NavEntry(route, metadata = mapOf(ROUTE to route), content = content)

private fun Scene<Route>.stack(): List<Route> = (previousEntries + entries).mapNotNull { it.metadata[ROUTE] as? Route }

/** NavDisplay's saved state per screen, then the frame a moving screen needs. */
@Composable
internal fun rememberScreenDecorators(): List<NavEntryDecorator<Route>> {
    val saved = rememberSaveableStateHolderNavEntryDecorator<Route>()
    return remember(saved) { listOf(saved, NavEntryDecorator { entry -> ScreenFrame { entry.Content() } }) }
}

/**
 * Opaque, so nothing shows through a moving page. A screen that is on its way out or covered takes
 * no touches: a second tap on a row or on Back would otherwise navigate twice.
 */
@Composable
private fun ScreenFrame(content: @Composable () -> Unit) {
    val transition = LocalNavAnimatedContentScope.current.transition
    val sliding = remember(transition) { derivedStateOf { transition.currentState != transition.targetState } }
    Box(
        Modifier
            .fillMaxSize()
            .background(TroupeTheme.colors.background)
            .blockTouches(transition) { transition.targetState != EnterExitState.Visible },
    ) {
        CompositionLocalProvider(LocalScreenSliding provides sliding, content = content)
    }
}
