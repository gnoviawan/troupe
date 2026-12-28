package dev.usetroupe.android.core.design

import android.content.Context
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlin.math.min

/** One short notice. A new [id] starts its time again, also when the words are the same. */
@Immutable
data class ToastMessage(
    val id: Long,
    val text: String,
    /** One word that takes it back: "Undo". */
    val action: String? = null,
    val error: Boolean = false,
)

/**
 * The time a toast stays. While a screen reader says its words the time does not run, so there is
 * always the whole of it to reach the action.
 */
class ToastClock(showMs: Long, readingMs: Long = 0L) {
    private var toRead = readingMs
    private var left = showMs

    val done: Boolean get() = left <= 0L

    fun pass(ms: Long) {
        val read = min(ms, toRead)
        toRead -= read
        left -= ms - read
    }

    companion object {
        const val SHOW_MS = 4_000L

        /** Time to reach Undo. */
        const val SHOW_WITH_ACTION_MS = 6_000L

        /** A screen reader's own start, then about 14 letters a second. */
        fun readingMs(words: String): Long = 1_000L + words.length * 70L
    }
}

private const val STEP_MS = 100L
private val ToastShape = RoundedCornerShape(16.dp)

/**
 * The notice over a page: ink on ground turned over, 8dp from the sides, with at most one action. Place
 * it 8dp over the composer or the tab bar, or 44dp from the bottom. It calls [onGone] when its time is
 * over or its action is tapped; set [toast] to null then. It leaves on its own time also when [toast] is
 * dropped at once. [onAction] comes after [onGone], so it can show the next notice ("Restored"): what it
 * takes back must not be read from [toast].
 */
@Composable
fun TroupeToast(toast: ToastMessage?, onGone: () -> Unit, modifier: Modifier = Modifier, onAction: () -> Unit = {}) {
    val motion = TroupeTheme.motion
    var last by remember { mutableStateOf(toast) }
    SideEffect { if (toast != null) last = toast }
    val shown = toast ?: last ?: return

    val reader = LocalContext.current.let { context ->
        remember(context) { context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager }
    }
    val timeouts = LocalAccessibilityManager.current
    val gone by rememberUpdatedState(onGone)
    LaunchedEffect(toast?.id) {
        toast ?: return@LaunchedEffect
        val wanted = if (toast.action == null) ToastClock.SHOW_MS else ToastClock.SHOW_WITH_ACTION_MS
        val show = timeouts?.calculateRecommendedTimeoutMillis(wanted, containsText = true, containsControls = toast.action != null) ?: wanted
        val words = listOfNotNull(toast.text, toast.action).joinToString()
        val clock = ToastClock(show, if (reader?.isTouchExplorationEnabled == true) ToastClock.readingMs(words) else 0L)
        while (!clock.done) {
            delay(STEP_MS)
            clock.pass(STEP_MS)
        }
        gone()
    }

    val visible = remember { MutableTransitionState(false) }
    visible.targetState = toast != null
    val rise = with(LocalDensity.current) { 12.dp.roundToPx() }
    AnimatedVisibility(
        visibleState = visible,
        enter = if (motion.reduced) motion.partIn else motion.partIn + slideInVertically(tween(TroupeDurations.FAST, easing = TroupeEasing.Out)) { rise },
        exit = if (motion.reduced) motion.partOut else motion.partOut + slideOutVertically(tween(TroupeDurations.PART_OUT, easing = TroupeEasing.Out)) { rise },
        modifier = modifier,
    ) {
        ToastCard(shown, closing = toast == null) {
            onGone()
            onAction()
        }
    }
}

@Composable
private fun ToastCard(toast: ToastMessage, closing: Boolean, onAction: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = TroupeLayout.RaisedMargin)
            .inertWhile(closing)
            .troupeShadow(TroupeTheme.shadows.dock, ToastShape, fill = colors.foreground)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .heightIn(min = 48.dp)
            .padding(start = 18.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (toast.error) Icon(TroupeIcons.AlertCircle, contentDescription = "Error", tint = colors.background, modifier = Modifier.size(18.dp))
        Text(
            toast.text,
            style = type.listTitle.copy(fontWeight = FontWeight.Normal),
            color = colors.background,
            modifier = Modifier.weight(1f).padding(vertical = 12.dp),
        )
        if (toast.action != null) {
            Box(
                Modifier.heightIn(min = 44.dp).clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onAction).padding(horizontal = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(toast.action, style = type.listTitle.copy(fontWeight = FontWeight.SemiBold), color = colors.background, maxLines = 1)
            }
        }
    }
}
