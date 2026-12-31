package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.largeText
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetHeight
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.feature.chat.files.statusInk

/** Lines of a background command's output its row shows before "View full log". */
private const val BACKGROUND_TAIL_LINES = 3

/**
 * The Work sheet (mockup `t-work`): the running plan, then Changes, Subagents and Background, each with its count.
 * The whole plan and the question before a discard are pages over the tabs. [sheet] says which one is up; the
 * screen owns it, so opening a diff or a subagent leaves it where it is for the way back.
 */
@Composable
internal fun WorkSheetView(
    state: ChatWorkUiState,
    sheet: WorkSheet,
    tabs: List<WorkTab>,
    onSheet: (WorkSheet) -> Unit,
    onEvent: (WorkEvent) -> Unit,
) {
    val changes = state.changes
    val count = changes.files.size
    // The plan goes with its turn, and its page with it.
    val planGone = sheet.page == WorkPage.Plan && state.plan.isEmpty()
    LaunchedEffect(planGone) { if (planGone) onSheet(sheet.back()) }
    var stopping by remember { mutableStateOf<SubagentRowState?>(null) }
    TroupeMobileSheet(
        visible = sheet.open,
        onDismissRequest = { onSheet(sheet.close()) },
        title = when (sheet.page) {
            null -> "Work"
            WorkPage.Plan -> "Plan"
            WorkPage.Discard -> discardQuestion(count)
        },
        path = listOfNotNull(sheet.page?.name),
        onBack = { onSheet(sheet.back()) },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        // Another tab holds another number of rows, and a turn adds to each of them.
        tall = { page -> page == null && tabs.size > 1 },
        tallHeight = SheetHeight.Page,
        pinned = { page ->
            if (page == null) {
                PlanSummary(state.plan) { onSheet(sheet.show(WorkPage.Plan)) }
                Segment(
                    options = tabs.map { SegmentOption(it, it.title, state.tabCount(it)) },
                    selected = sheet.tab,
                    onSelect = { onSheet(sheet.select(it)) },
                    label = "Work",
                    modifier = Modifier.padding(horizontal = TroupeLayout.SheetInset).padding(bottom = 8.dp),
                )
            }
        },
        footer = when {
            sheet.page == WorkPage.Discard -> ({ _ -> DiscardButtons(changes.turnActive, sheet, onSheet, onEvent) })
            sheet.page == null && sheet.tab == WorkTab.Changes && count > 0 && (state.canOpenGit || changes.discardable) ->
                ({ _ -> ChangesButtons(changes, state.canOpenGit, onEvent) { onSheet(sheet.show(WorkPage.Discard)) } })
            else -> null
        },
    ) { page ->
        when (page) {
            WorkPage.Plan.name -> PlanPage(state.plan)
            WorkPage.Discard.name -> RowNote("New files are deleted, and your own edits in these files go too. You can't undo this.", Modifier.padding(bottom = 12.dp))
            else -> when (sheet.tab) {
                WorkTab.Changes -> ChangesTab(changes, onEvent)
                WorkTab.Subagents -> SubagentsTab(state, onEvent) { stopping = it }
                WorkTab.Background -> BackgroundTab(state)
            }
        }
    }
    SheetHost(stopping) { row ->
        StopSubagentSheet(row.title, onDismiss = { stopping = null }) {
            stopping = null
            onEvent(WorkEvent.StopSubagent(row.toolCallId))
        }
    }
}

/** Asks before a subagent stops, from its row and from its own page. */
@Composable
fun StopSubagentSheet(name: String, onDismiss: () -> Unit, visible: Boolean = true, onStop: () -> Unit) = ConfirmSheet(
    visible = visible,
    onDismissRequest = onDismiss,
    question = "Stop “$name”?",
    message = "Its work so far is kept.",
    confirmLabel = "Stop",
    destructive = true,
    onConfirm = onStop,
)

// ---- Changes -----------------------------------------------------------------------------------

/** What the page before a discard asks. */
fun discardQuestion(count: Int): String = "Discard changes in ${plural(count, "file")}?"

private val ChangesUiState.discardable get() = canDiscard && source == ChangesSource.Git

@Composable
private fun ChangesTab(changes: ChangesUiState, onEvent: (WorkEvent) -> Unit) {
    val files = changes.files
    if (files.isEmpty()) {
        RowNote(if (changes.source == ChangesSource.Git) "Nothing from this chat is waiting to be committed." else "No changes from this chat yet.")
        return
    }
    files.forEach { file -> ChangedFileRow(file) { onEvent(WorkEvent.OpenChangedFile(file.path)) } }
    when {
        changes.discardError != null -> Text(
            changes.discardError,
            style = TroupeTheme.typography.listSecond,
            color = TroupeTheme.colors.destructive,
            modifier = Modifier.padding(horizontal = TroupeLayout.SheetInset, vertical = 6.dp),
        )
        changes.discardable && changes.turnActive -> RowNote(STOP_TO_DISCARD)
        files.any { it.unseen } -> RowNote("A blue dot marks changes you have not opened yet.")
    }
}

@Composable
private fun ChangesButtons(changes: ChangesUiState, canOpenGit: Boolean, onEvent: (WorkEvent) -> Unit, onDiscard: () -> Unit) = ButtonRow(equal = true) {
    if (canOpenGit) {
        TroupeButton("Open files", onClick = { onEvent(WorkEvent.OpenGit) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
    }
    if (changes.discardable) {
        val enabled = !changes.turnActive && !changes.discarding
        TroupeButton(
            onClick = onDiscard,
            variant = TroupeButtonVariant.Secondary,
            size = TroupeButtonSize.Phone,
            enabled = enabled,
            modifier = Modifier.testTag("discard-all"),
        ) {
            Text(
                if (changes.discarding) "Discarding…" else "Discard all",
                color = if (enabled) TroupeTheme.colors.destructive else Color.Unspecified,
                textAlign = TextAlign.Center,
                maxLines = 2,
                modifier = Modifier.padding(vertical = 8.dp),
            )
        }
    }
}

@Composable
private fun DiscardButtons(turnActive: Boolean, sheet: WorkSheet, onSheet: (WorkSheet) -> Unit, onEvent: (WorkEvent) -> Unit) = Column {
    ButtonRow(equal = true) {
        TroupeButton(
            "Discard",
            onClick = {
                onSheet(sheet.back())
                onEvent(WorkEvent.DiscardAll)
            },
            variant = TroupeButtonVariant.Destructive,
            size = TroupeButtonSize.Phone,
            enabled = !turnActive,
            modifier = Modifier.testTag("discard-confirm"),
        )
        TroupeButton("Cancel", onClick = { onSheet(sheet.back()) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
    }
    if (turnActive) {
        Text(
            STOP_TO_DISCARD,
            style = TroupeTheme.typography.listSecond,
            color = TroupeTheme.colors.mutedForeground,
            modifier = Modifier.padding(start = 4.dp, top = 8.dp, end = 4.dp),
        )
    }
}

private const val STOP_TO_DISCARD = "Stop the turn to discard."

/** Git's letter for what happened to a file. */
private fun ChangedFileStatus.letter(): String = when (this) {
    ChangedFileStatus.Added, ChangedFileStatus.Untracked -> "A"
    ChangedFileStatus.Deleted -> "D"
    ChangedFileStatus.Renamed -> "R"
    ChangedFileStatus.Modified, ChangedFileStatus.Staged -> "M"
}

/** A path up to this long is read whole beside its counts; a longer one has its folder under the name. */
private const val PATH_IN_ONE_LINE = 28

/** One file: its path, how much changed and git's letter. The dot says that its diff was not opened yet. */
@Composable
private fun ChangedFileRow(file: ChangedFile, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val name = changedFileName(file.path)
    val path = if (file.dir.isEmpty()) name else "${file.dir}/$name"
    val whole = path.length <= PATH_IN_ONE_LINE
    val stat = diffStatText(file.added, file.removed, alwaysShowAdded = file.removed == 0)
    val letter = file.status?.let { SpanStyle(color = statusInk(it), fontWeight = FontWeight.SemiBold) to it.letter() }
    SheetRow(
        title = if (whole) path else name,
        subtitle = file.dir.takeUnless { whole },
        leading = {
            Box(Modifier.size(20.dp)) {
                Icon(TroupeIcons.FileDiff, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
                if (file.unseen) Box(Modifier.align(Alignment.TopEnd).size(7.dp).background(colors.primary, TroupeRadii.Full))
            }
        },
        value = buildAnnotatedString {
            stat?.let { append(it) }
            letter?.let { (ink, text) -> withStyle(ink) { append("   $text") } }
        }.takeIf { it.isNotEmpty() },
        modifier = Modifier.semantics {
            contentDescription = listOfNotNull(
                path,
                file.status?.label?.lowercase(),
                "${file.added} added, ${file.removed} removed",
                "not opened yet".takeIf { file.unseen },
            ).joinToString(", ")
        },
        onClick = onOpen,
    )
}

/** The file name a changed-file row shows. */
internal fun changedFileName(path: String): String = baseName(path).ifEmpty { path }

// ---- Subagents ---------------------------------------------------------------------------------

/** "Working, 48s, Reading signup.spec.ts": the state first, in its colour when it needs a look. */
@Composable
private fun SubagentRowState.words(): AnnotatedString {
    val colors = TroupeTheme.colors
    val (word, ink) = when {
        status == SubagentStatus.Running && stopping -> "Stopping" to null
        status == SubagentStatus.Running && waiting -> "Needs you" to colors.warning
        status == SubagentStatus.Running -> "Working" to null
        status == SubagentStatus.Failed -> "Failed" to colors.destructive
        status == SubagentStatus.Done -> "Done" to null
        else -> "Stopped" to null
    }
    return buildAnnotatedString {
        if (ink == null) append(word) else withStyle(SpanStyle(color = ink)) { append(word) }
        listOfNotNull(elapsedMs?.let(::formatStepDuration), detail?.takeIf { it != word }).forEach { append(", $it") }
    }
}

@Composable
private fun SubagentsTab(state: ChatWorkUiState, onEvent: (WorkEvent) -> Unit, onStop: (SubagentRowState) -> Unit) {
    val rows = state.subagents
    if (rows.isEmpty()) {
        RowNote("No subagents in this turn.")
        return
    }
    val ids = rows.map { it.toolCallId }
    var pages by rememberSubagentPages(state.turnSeq) { SubagentPages.of(rows, SUBAGENTS_PER_PAGE) }
    val shown = pages.shown(rows)
    // Large letters leave no room for what it does behind the state and the time.
    val lines = if (largeText()) 2 else 1
    shown.forEach { row ->
        key(row.toolCallId) {
            SheetRow(
                title = row.title,
                subtitle = row.words(),
                subtitleLines = lines,
                leading = {
                    val bot = @Composable { Icon(TroupeIcons.Bot, contentDescription = null, tint = TroupeTheme.colors.secondaryForeground, modifier = Modifier.size(20.dp)) }
                    row.agentLogo?.let { AgentLogo(spec = it, size = 20.dp, placeholder = bot) } ?: bot()
                },
                chevron = true,
                onLongClick = if (row.canStop && !row.stopping) ({ onStop(row) }) else null,
                onLongClickLabel = "Stop",
                onClick = { onEvent(WorkEvent.OpenSubagent(row.toolCallId, ids)) },
            )
        }
    }
    val hidden = rows.size - shown.size
    if (hidden > 0) SheetRow(title = moreSubagents(hidden), icon = TroupeIcons.ChevronDown) { pages = pages.more() }
    subagentWaitingLabel(state.waitingBackground)?.let { RowNote(it) }
    if (rows.any { it.canStop && !it.stopping }) RowNote("Hold a running one to stop it.")
}

// ---- Background --------------------------------------------------------------------------------

/** How a command did, in a word. */
enum class CommandOutcome(val word: String) { Running("Running"), Passed("Passed"), Failed("Failed"), Ended("Ended") }

fun BackgroundRow.outcome(): CommandOutcome = when {
    command.state == BackgroundCommandState.Running -> CommandOutcome.Running
    exitCode == 0 -> CommandOutcome.Passed
    exitCode != null -> CommandOutcome.Failed
    else -> CommandOutcome.Ended
}

/** The row's second line: "Running, 4m 0s", "Passed, 38s", "Failed, exit 1, 6s". */
fun BackgroundRow.detail(nowMs: Long): String {
    val outcome = outcome()
    val end = if (outcome == CommandOutcome.Running) nowMs else command.endedAtMs ?: nowMs
    val exit = "exit $exitCode".takeIf { outcome == CommandOutcome.Failed }
    return listOfNotNull(outcome.word, exit, formatStepDuration(end - command.startedAtMs)).joinToString(", ")
}

/** The commands, running ones first. One with output opens to its last lines. The host has no way to stop one, so there is no Stop. */
@Composable
private fun BackgroundTab(state: ChatWorkUiState) {
    val rows = state.background
    if (rows.isEmpty()) {
        RowNote("No commands running in the background.")
        return
    }
    val running = rows.count { it.outcome() == CommandOutcome.Running }
    rows.sortedBy { it.outcome() != CommandOutcome.Running }.forEach { BackgroundCommandRow(it, state.nowMs) }
    if (running > 0) RowNote("${state.agentName ?: "The agent"} gets each result when the command ends.")
}

@Composable
private fun BackgroundCommandRow(row: BackgroundRow, nowMs: Long) {
    val colors = TroupeTheme.colors
    val command = row.command
    var open by rememberSaveable(command.toolCallId) { mutableStateOf(false) }
    val lines = remember(row.output) { row.output.lineSequence().map { it.trimEnd() }.filter { it.isNotBlank() }.toList() }
    val detail = row.detail(nowMs)
    Column {
        SheetRow(
            title = command.command?.takeIf { it.isNotBlank() } ?: command.title.ifBlank { "Command" },
            subtitle = buildAnnotatedString {
                if (row.outcome() == CommandOutcome.Failed) withStyle(SpanStyle(color = colors.destructive)) { append(detail) } else append(detail)
            },
            icon = TroupeIcons.Terminal,
            end = if (lines.isEmpty()) null else ({ DisclosureChevron(open, size = 18.dp, tint = colors.mutedForeground) }),
            modifier = Modifier.semantics { if (lines.isNotEmpty()) stateDescription = if (open) "Expanded" else "Collapsed" },
            onClick = if (lines.isEmpty()) null else ({ open = !open }),
        )
        ChatCollapse(open) { CommandOutput(command.toolCallId, lines) }
    }
}

@Composable
private fun CommandOutput(id: String, lines: List<String>) {
    val colors = TroupeTheme.colors
    var full by rememberSaveable("$id:full") { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().padding(horizontal = TroupeLayout.SheetInset).padding(bottom = 6.dp)) {
        Box(
            Modifier
                .fillMaxWidth()
                .heightIn(max = if (full) 320.dp else 120.dp)
                .background(colors.muted, TroupeRadii.ButtonShape)
                .verticalScroll(rememberScrollState(), enabled = full)
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 14.dp, vertical = 12.dp),
        ) {
            Text((if (full) lines else lines.takeLast(BACKGROUND_TAIL_LINES)).joinToString("\n"), style = TroupeTheme.typography.command, color = colors.secondaryForeground, softWrap = false)
        }
        if (lines.size > BACKGROUND_TAIL_LINES) {
            Row(
                Modifier.heightIn(min = 44.dp).clickable(interactionSource = null, indication = null, role = Role.Button) { full = !full },
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(TroupeIcons.Maximize2, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
                Text(if (full) "Show less" else "View full log", style = TroupeTheme.typography.control, color = colors.secondaryForeground)
            }
        }
    }
}
