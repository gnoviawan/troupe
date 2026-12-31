package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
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

/** Keeps the Work sheet open where it is across rotation and process death. */
private val WorkSheetSaver = Saver<WorkSheet, String>(
    save = { "${it.open}:${it.tab.name}:${it.page?.name.orEmpty()}" },
    restore = { saved ->
        val (open, tab, page) = saved.split(':', limit = 3)
        WorkSheet(
            open = open.toBoolean(),
            tab = WorkTab.entries.firstOrNull { it.name == tab } ?: WorkTab.Changes,
            page = WorkPage.entries.firstOrNull { it.name == page },
        )
    },
)

/**
 * The chat with its Work sheet over it. [content] is the transcript and the input; it gets the line that says what
 * runs ([WorkDock]) and draws it on the input's own surface. Work rows inside [content] read [LocalWorkEnvironment],
 * and their [WorkEvent.OpenWork] opens the sheet here.
 *
 * [initialSheet] opens the sheet on that tab on first composition (previews and screenshots).
 */
@Composable
fun ChatWorkScreen(
    state: ChatWorkUiState,
    onEvent: (WorkEvent) -> Unit,
    modifier: Modifier = Modifier,
    initialSheet: WorkTab? = null,
    content: @Composable ColumnScope.(dock: WorkDock?) -> Unit,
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
    // The same instance from one second to the next, so the content around it skips every tick.
    val line = state.workLine().takeUnless { state.stripHidden }
    val rest = state.restLine()
    val dock = remember(line, rest, tabs) { line?.let { WorkDock(it, rest, onOpen = { tab -> sheet = sheet.openOn(tab, tabs) }) } }

    CompositionLocalProvider(LocalWorkEnvironment provides environment) {
        Box(modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize()) { content(dock) }
            WorkSheetView(
                state = state,
                sheet = sheet,
                tabs = tabs,
                onSheet = { sheet = it },
                onEvent = handle,
            )
        }
    }
}
