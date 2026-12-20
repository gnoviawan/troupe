package dev.usetroupe.android.feature.chat.work

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Keeps the Work sheet open on its tab across rotation and process death. */
private val WorkSheetSaver = Saver<WorkSheet, String>(
    save = { "${it.open}:${it.tab.name}" },
    restore = { saved ->
        val (open, tab) = saved.split(':', limit = 2)
        WorkSheet(open = open.toBoolean(), tab = WorkTab.entries.firstOrNull { it.name == tab } ?: WorkTab.Plan)
    },
)

/**
 * The chat's work surface around the chat column: [content] is the transcript and the dock, and it
 * places the live strip it is handed right above the composer (mockup `chat-working`). The Work
 * sheet covers everything. Work rows inside [content] read [LocalWorkEnvironment].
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
    content: @Composable ColumnScope.(strip: @Composable () -> Unit) -> Unit,
) {
    var sheet by rememberSaveable(stateSaver = WorkSheetSaver) {
        mutableStateOf(WorkSheet(open = initialSheet != null, tab = initialSheet ?: WorkTab.Plan))
    }
    val environment = remember(state, onEvent) { state.environment(onEvent) }
    // Keyed on what the strip shows, not on the clock: one strip instance per change, so the
    // per-second tick of a running turn does not recompose it.
    val strip = remember(state.status, state.plan, state.changes, state.subagents, state.background, state.parent) { state.strip }
    val tabs = remember(state.changes.hidden) { workTabs(state.changes.hidden) }
    LaunchedEffect(tabs) { if (sheet.tab !in tabs) sheet = sheet.select(tabs.first()) }

    // Captures no clock: strong skipping keeps this lambda while the strip and the sheet hold still,
    // so the content around it skips on each tick.
    val shown = strip.visible && !state.stripHidden
    val stripSlot: @Composable () -> Unit = {
        AnimatedVisibility(
            visible = shown,
            enter = fadeIn() + expandVertically(),
            exit = fadeOut() + shrinkVertically(),
        ) {
            LiveStripBar(
                strip = strip,
                onTap = { tap -> sheet = sheet.onTap(tap, strip, tabs) },
                onParent = { onEvent(WorkEvent.OpenParent) },
                modifier = Modifier.padding(start = 12.dp, end = 12.dp, top = 8.dp),
            )
        }
    }

    CompositionLocalProvider(LocalWorkEnvironment provides environment) {
        Box(modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize()) { content(stripSlot) }
            WorkSheetView(
                state = state,
                sheet = sheet,
                tabs = tabs,
                onSheet = { sheet = it },
                onEvent = onEvent,
                subagentRow = subagentRow,
            )
        }
    }
}
