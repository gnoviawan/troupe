package dev.usetroupe.android.feature.chat.work

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.MultiContentMeasurePolicy
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.composer.MAX_ROOM

/** Keeps the Work sheet open on its tab across rotation and process death. */
private val WorkSheetSaver = Saver<WorkSheet, String>(
    save = { "${it.open}:${it.tab.name}" },
    restore = { saved ->
        val (open, tab) = saved.split(':', limit = 2)
        WorkSheet(open = open.toBoolean(), tab = WorkTab.entries.firstOrNull { it.name == tab } ?: WorkTab.Changes)
    },
)

/** The dock's rows open and close on the collapse timing of `docs/design/motion.md`. */
private const val DOCK_IN = 200
private const val DOCK_OUT = TroupeDurations.QUICK

private fun <T> dockTween(durationMs: Int): FiniteAnimationSpec<T> = tween(durationMs, easing = TroupeEasing.Out)

/**
 * The chat's work surface around the chat column: [content] is the transcript and the dock, and it
 * places the dock slot it is handed right above the composer card (v2 `C1`, `C5`): the plan panel
 * while a plan runs, then the live strip, each 8dp above what follows. The slot draws no side
 * padding; the caller's column does.
 * The Work sheet covers everything. Work rows inside [content] read [LocalWorkEnvironment], and
 * their [WorkEvent.OpenWork] opens the sheet here.
 *
 * [initialSheet] opens the sheet on that tab on first composition (previews and screenshots).
 */
@Composable
fun ChatWorkScreen(
    state: ChatWorkUiState,
    onEvent: (WorkEvent) -> Unit,
    modifier: Modifier = Modifier,
    initialSheet: WorkTab? = null,
    subagentRow: SubagentRowContent = DefaultSubagentRow,
    content: @Composable ColumnScope.(dock: @Composable () -> Unit) -> Unit,
) {
    var sheet by rememberSaveable(stateSaver = WorkSheetSaver) {
        mutableStateOf(WorkSheet(open = initialSheet != null, tab = initialSheet ?: WorkTab.Changes))
    }
    val tabs = remember(state.changes.hidden) { workTabs(state.changes.hidden) }
    LaunchedEffect(tabs) { if (sheet.tab !in tabs) sheet = sheet.select(tabs.first()) }
    val handle: (WorkEvent) -> Unit = remember(onEvent, tabs) {
        { event -> if (event is WorkEvent.OpenWork) sheet = sheet.openOn(event.tab, tabs) else onEvent(event) }
    }
    val clock = remember { mutableLongStateOf(state.nowMs) }
    clock.longValue = state.nowMs
    val clockless = state.copy(nowMs = 0)
    val environment = remember(clockless, handle) { clockless.environment(clock, handle) }
    // One strip instance while what it shows holds still: a running subagent's row changes on every
    // clock tick, but the strip only counts rows, so equal strips keep the instance and skip.
    val computed = state.strip
    val strip = remember(computed) { computed }
    // The plan docks only while the turn runs (v2 `C5`): a plan the agent left unfinished in an
    // ended turn would otherwise sit over the transcript for good.
    val plan = state.plan.takeIf { it.isNotEmpty() && !isSettledPlan(it) && state.status is StripStatus.Working }

    // Captures no clock: strong skipping keeps this lambda while the strip and the sheet hold still,
    // so the content around it skips on each tick.
    val shown = strip.visible && !state.stripHidden
    val lastPlan = remember { mutableStateOf(plan) }
    if (plan != null) lastPlan.value = plan
    val reduced = TroupeTheme.reducedMotion
    val enter = if (reduced) EnterTransition.None else fadeIn(dockTween(DOCK_IN)) + expandVertically(dockTween(DOCK_IN))
    val exit = if (reduced) ExitTransition.None else fadeOut(dockTween(DOCK_OUT)) + shrinkVertically(dockTween(DOCK_OUT))
    val dockSlot: @Composable () -> Unit = {
        Layout(
            contents = listOf(
                {
                    AnimatedVisibility(visible = plan != null && !state.stripHidden, enter = enter, exit = exit) {
                        lastPlan.value?.let { PlanDock(it, Modifier.padding(bottom = 8.dp)) }
                    }
                },
                {
                    AnimatedVisibility(visible = shown, enter = enter, exit = exit) {
                        LiveStripBar(
                            strip = strip,
                            onTap = { tap -> sheet = sheet.onTap(tap, strip, tabs) },
                            onParent = { onEvent(WorkEvent.OpenParent) },
                            modifier = Modifier.padding(bottom = 8.dp),
                        )
                    }
                },
            ),
            modifier = Modifier.fillMaxWidth(),
            measurePolicy = DockRoom,
        )
    }

    CompositionLocalProvider(LocalWorkEnvironment provides environment) {
        Box(modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize()) { content(dockSlot) }
            WorkSheetView(
                state = state,
                sheet = sheet,
                tabs = tabs,
                onSheet = { sheet = it },
                onEvent = handle,
                subagentRow = subagentRow,
            )
        }
    }
}

/** The plan over the strip. On a short screen the strip stays the longest, and the plan scrolls down to its header first. */
private object DockRoom : MultiContentMeasurePolicy {
    override fun MeasureScope.measure(measurables: List<List<Measurable>>, constraints: Constraints): MeasureResult {
        val (plans, strips) = measurables
        val width = constraints.maxWidth
        var left = constraints.maxHeight.coerceAtMost(MAX_ROOM)
        fun Measurable.takeIfItFits() =
            if (minIntrinsicHeight(width) <= left) measure(Constraints(maxWidth = width, maxHeight = left)).also { left -= it.height } else null

        val strip = strips.firstOrNull()?.takeIfItFits()
        val plan = plans.firstOrNull()?.takeIfItFits()
        val top = plan?.height ?: 0
        return layout(width, top + (strip?.height ?: 0)) {
            plan?.placeRelative(0, 0)
            strip?.placeRelative(0, top)
        }
    }
}
