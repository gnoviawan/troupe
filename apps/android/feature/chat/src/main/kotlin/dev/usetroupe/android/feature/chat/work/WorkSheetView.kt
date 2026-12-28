package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.core.model.BackgroundCommandState

/** How the Subagents tab draws one subagent; the app passes the Home chat row. */
typealias SubagentRowContent = @Composable (row: SubagentRowState, onOpen: () -> Unit, onLongPress: (() -> Unit)?) -> Unit

/** The work rows' own subagent row, for previews and screenshots without the app. */
val DefaultSubagentRow: SubagentRowContent = { row, onOpen, _ -> SubagentRow(row, onOpen = onOpen, popover = true) }

private val CardShape = RoundedCornerShape(16.dp)

/** Lines of a background command's output its card shows before "View full log". */
private const val BACKGROUND_TAIL_LINES = 3

/**
 * The Work sheet (v2 `F1`, `F5`): one sheet, three tabs, Changes, Subagents and Background, each
 * with its count. [sheet] says which tab is up; the screen owns it.
 */
@Composable
fun WorkSheetView(
    state: ChatWorkUiState,
    sheet: WorkSheet,
    tabs: List<WorkTab>,
    onSheet: (WorkSheet) -> Unit,
    onEvent: (WorkEvent) -> Unit,
    subagentRow: SubagentRowContent,
) {
    TroupeMobileSheet(
        visible = sheet.open,
        onDismissRequest = { onSheet(sheet.close()) },
        title = "Work",
        bodyPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) { _ ->
        // The sheet's body already scrolls (and pads for the navigation bar), so the tabs and their
        // bodies are plain columns inside it: a second vertical scroll would measure unbounded.
        Column(Modifier.fillMaxWidth()) {
            WorkTabs(tabs, sheet.tab, count = state::tabCount) { onSheet(sheet.select(it)) }
            // Opening a diff or a subagent leaves the sheet up on its tab, so back lands here
            // (mockup `d-subagent-detail`: back returns to the Subagents tab).
            when (sheet.tab) {
                WorkTab.Changes -> ChangesTab(state.changes, state.canOpenGit, onEvent)
                WorkTab.Subagents -> SubagentsTab(state, subagentRow, onOpen = { id ->
                    onEvent(WorkEvent.OpenSubagent(id, state.subagents.map { it.toolCallId }))
                }, onEvent = onEvent)
                WorkTab.Background -> BackgroundTab(state)
            }
        }
    }
}

/** The segmented control: a muted track, the picked tab on a keycap, each title with its muted count (`.seg2`). */
@Composable
private fun WorkTabs(tabs: List<WorkTab>, selected: WorkTab, count: (WorkTab) -> Int?, onSelect: (WorkTab) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .padding(bottom = 4.dp)
            .background(colors.muted, TroupeRadii.XlShape)
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        tabs.forEach { tab ->
            val on = tab == selected
            val n = count(tab)
            Row(
                Modifier
                    .weight(1f)
                    .height(48.dp)
                    .then(if (on) Modifier.keycap(RoundedCornerShape(9.dp)) else Modifier)
                    .clip(RoundedCornerShape(9.dp))
                    .clickable(role = Role.Tab) { onSelect(tab) }
                    .testTag("work-tab-${tab.name.lowercase()}")
                    .semantics(mergeDescendants = true) {
                        this.selected = on
                        // The title alone, so it never reads like the strip's "Subagents, 2" segment.
                        contentDescription = tab.title
                        if (n != null) stateDescription = "$n"
                    },
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    tab.title,
                    style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                    color = if (on) colors.foreground else colors.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                )
                if (n != null) Text("$n", style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1, softWrap = false)
            }
        }
    }
}

/** A tab's body: 16dp sides; the sheet scrolls it. */
@Composable
private fun TabBody(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}

/** "1 running · 2 done": the lead in the foreground, the rest muted. */
@Composable
private fun TabHeader(lead: String, rest: String? = null) {
    val colors = TroupeTheme.colors
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(color = colors.foreground, fontWeight = FontWeight.SemiBold)) { append(lead) }
            if (!rest.isNullOrEmpty()) withStyle(SpanStyle(color = colors.mutedForeground)) { append("  $rest") }
        },
        style = TroupeTheme.typography.body,
        modifier = Modifier.padding(top = 4.dp).semantics { heading() },
    )
}

@Composable
private fun TabNote(text: String) {
    Text(text, style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground)
}

/** A grouped card on the sheet: `card` fill, the control shadow, 16dp corners. */
@Composable
private fun SheetCard(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().troupeShadow(TroupeTheme.shadows.control, CardShape, fill = TroupeTheme.colors.card).clip(CardShape),
        content = content,
    )
}

@Composable
private fun RowDivider() {
    Box(Modifier.fillMaxWidth().padding(start = 68.dp).height(TroupeHairline.Thin).background(TroupeTheme.colors.border))
}

// ---- Changes -----------------------------------------------------------------------------------

/** "This chat · 3 files, not committed": what the list holds and where it came from. */
fun changesHeading(changes: ChangesUiState): String {
    val files = plural(changes.files.size, "file")
    return if (changes.source == ChangesSource.Git) "This chat · $files, not committed" else "This chat · $files"
}

/** The in-place confirm's question (`ChangesPanel.tsx` discard confirm). */
fun discardQuestion(count: Int): String =
    "Discard changes in ${plural(count, "file")}? New files are deleted, and your own edits in these files go too. You can't undo this."

@Composable
private fun ChangesTab(changes: ChangesUiState, canOpenGit: Boolean, onEvent: (WorkEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val files = changes.files
    if (files.isEmpty()) {
        TabBody { TabNote(if (changes.source == ChangesSource.Git) "Nothing from this chat is waiting to be committed." else "No changes from this chat yet.") }
        return
    }
    GroupLabel(changesHeading(changes)) { DiffStat(changes.added, changes.removed, alwaysShowAdded = true) }
    Group {
        files.forEachIndexed { index, file ->
            if (index > 0) GroupDivider()
            ChangedFileRow(file) { onEvent(WorkEvent.OpenChangedFile(file.path)) }
        }
    }
    var confirming by rememberSaveable { mutableStateOf(false) }
    val discardable = changes.canDiscard && changes.source == ChangesSource.Git
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (confirming && discardable) {
            Text(
                discardQuestion(files.size),
                style = TroupeTheme.typography.row,
                color = colors.foreground,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                TroupeButton(text = "Cancel", onClick = { confirming = false }, variant = TroupeButtonVariant.Secondary, modifier = Modifier.weight(1f))
                TroupeButton(
                    text = "Discard",
                    onClick = {
                        confirming = false
                        onEvent(WorkEvent.DiscardAll)
                    },
                    variant = TroupeButtonVariant.Destructive,
                    modifier = Modifier.weight(1f).testTag("discard-confirm"),
                )
            }
        } else {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (canOpenGit) {
                    TroupeButton(text = "Open in Git", onClick = { onEvent(WorkEvent.OpenGit) }, variant = TroupeButtonVariant.Secondary, modifier = Modifier.weight(1f))
                }
                if (discardable) {
                    TroupeButton(
                        onClick = { confirming = true },
                        variant = TroupeButtonVariant.Secondary,
                        enabled = !changes.turnActive && !changes.discarding,
                        modifier = Modifier.weight(1f).testTag("discard-all"),
                    ) {
                        Text(if (changes.discarding) "Discarding…" else "Discard all", style = TroupeTheme.typography.button, color = colors.destructive, maxLines = 1)
                    }
                }
            }
            when {
                changes.discardError != null -> Text(changes.discardError, style = TroupeTheme.typography.row, color = colors.destructive)
                discardable && changes.turnActive -> TabNote("Stop the turn to discard.")
                files.any { it.unseen } -> TabNote("A blue dot marks changes you have not opened yet.")
            }
        }
    }
}

private fun ChangedFileStatus?.word(): String? = when (this) {
    ChangedFileStatus.Added, ChangedFileStatus.Untracked -> "new"
    ChangedFileStatus.Deleted -> "deleted"
    ChangedFileStatus.Renamed -> "moved"
    else -> null
}

/** One file (v2 `F1`): its icon, name over folder, then `+a −b`; a tap opens the full-screen diff. */
@Composable
private fun ChangedFileRow(file: ChangedFile, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val name = changedFileName(file.path)
    val where = listOfNotNull(file.dir.ifEmpty { null }, file.status.word()).joinToString(" · ")
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 60.dp)
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClickLabel = "Open diff", onClick = onOpen)
            .semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull(
                    name,
                    where.ifEmpty { null },
                    "${file.added} added, ${file.removed} removed",
                    "not opened yet".takeIf { file.unseen },
                ).joinToString(", ")
            }
            .padding(horizontal = 14.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.File, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(name, style = TroupeTheme.typography.sheetRowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (file.unseen) Box(Modifier.size(6.dp).background(colors.primary, TroupeRadii.Full))
            }
            if (where.isNotEmpty()) {
                Text(where, style = TroupeTheme.typography.sheetRowSubtitle, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        DiffStat(file.added, file.removed, alwaysShowAdded = file.removed == 0 || file.added > 0)
    }
}

/** The file name a changed-file row shows. */
internal fun changedFileName(path: String): String = baseName(path).ifEmpty { path }

/** A group's label over its card (`.slab`), with an optional trailing summary. */
@Composable
private fun GroupLabel(text: String, trailing: (@Composable () -> Unit)? = null) {
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 8.dp).semantics(mergeDescendants = true) { heading() },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, style = TroupeTheme.typography.sheetRowSubtitle, color = TroupeTheme.colors.mutedForeground, modifier = Modifier.weight(1f))
        trailing?.invoke()
    }
}

/** A grouped card (`.grp`): muted fill, 12dp corners, hairline edge. */
@Composable
private fun Group(content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .background(TroupeTheme.colors.muted, shape)
            .border(TroupeHairline.Thin, TroupeTheme.colors.border, shape)
            .clip(shape),
        content = content,
    )
}

@Composable
private fun GroupDivider() {
    Box(Modifier.fillMaxWidth().padding(start = 44.dp).height(TroupeHairline.Thin).background(TroupeTheme.colors.border))
}

// ---- Subagents ---------------------------------------------------------------------------------

@Composable
private fun SubagentsTab(state: ChatWorkUiState, subagentRow: SubagentRowContent, onOpen: (String) -> Unit, onEvent: (WorkEvent) -> Unit) {
    var confirmStop by remember { mutableStateOf<SubagentRowState?>(null) }
    val rows = state.subagents
    TabBody {
        if (rows.isEmpty()) {
            TabNote("No subagents in this turn.")
            return@TabBody
        }
        val running = rows.filter { it.status == SubagentStatus.Running }
        val settled = rows - running.toSet()
        val counts = countSubagents(rows.map { it.status })
        val parts = subagentCountSummary(counts).split(", ")
        TabHeader(parts.first(), parts.drop(1).joinToString(" · ").ifEmpty { null })
        subagentWaitingLabel(state.waitingBackground)?.let { TabNote(it) }
        val row: @Composable (SubagentRowState) -> Unit = { r ->
            subagentRow(r, { onOpen(r.toolCallId) }, if (r.canStop && !r.stopping) ({ confirmStop = r }) else null)
        }
        if (running.isNotEmpty()) {
            SheetCard { running.forEachIndexed { i, r -> if (i > 0) RowDivider(); row(r) } }
        }
        if (settled.isNotEmpty()) {
            if (running.isNotEmpty()) Text("Done", style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground)
            SheetCard { settled.forEachIndexed { i, r -> if (i > 0) RowDivider(); row(r) } }
        }
        TabNote(if (running.any { it.canStop }) "Each one is a chat. Tap to open it, or press and hold a running one to stop it." else "Each one is a chat. Tap to open it in the chat screen.")
    }
    val target = confirmStop
    TroupePhoneModal(
        visible = target != null,
        onDismissRequest = { confirmStop = null },
        title = "Stop agent?",
        message = "Its work so far is kept.",
        confirmLabel = "Stop",
        destructive = true,
        onConfirm = {
            target?.let { onEvent(WorkEvent.StopSubagent(it.toolCallId)) }
            confirmStop = null
        },
    )
}

// ---- Background --------------------------------------------------------------------------------

/** How a command did (v2 `F5`): an icon and a word, never colour alone. */
enum class CommandOutcome(val word: String) { Running("Running"), Passed("Passed"), Failed("Failed"), Ended("Ended") }

fun BackgroundRow.outcome(): CommandOutcome = when {
    command.state == BackgroundCommandState.Running -> CommandOutcome.Running
    exitCode == 0 -> CommandOutcome.Passed
    exitCode != null -> CommandOutcome.Failed
    else -> CommandOutcome.Ended
}

/** The row's second line: "4m" while it runs, "Passed · exit 0 · 38s" once it ended. */
fun BackgroundRow.detail(nowMs: Long): String {
    val outcome = outcome()
    val end = command.endedAtMs ?: nowMs
    val took = formatSubagentElapsed((if (outcome == CommandOutcome.Running) nowMs else end) - command.startedAtMs)
    return when (outcome) {
        CommandOutcome.Running -> took
        CommandOutcome.Ended -> "Ended · $took"
        else -> "${outcome.word} · exit $exitCode · $took"
    }
}

/**
 * Running commands, then finished ones with their exit code (v2 `F5`). A row with output opens to
 * its last lines and "View full log". No Stop: the host has no method to stop one yet.
 */
@Composable
private fun BackgroundTab(state: ChatWorkUiState) {
    val rows = state.background
    if (rows.isEmpty()) {
        TabBody { TabNote("No commands running in the background.") }
        return
    }
    val running = rows.filter { it.command.state == BackgroundCommandState.Running }
    val finished = rows - running.toSet()
    if (running.isNotEmpty()) {
        GroupLabel("Running")
        Group { running.forEachIndexed { i, row -> if (i > 0) GroupDivider(); BackgroundCommandRow(row, state.nowMs) } }
    }
    if (finished.isNotEmpty()) {
        GroupLabel("Finished")
        Group { finished.forEachIndexed { i, row -> if (i > 0) GroupDivider(); BackgroundCommandRow(row, state.nowMs) } }
    }
    if (running.isNotEmpty()) {
        Box(Modifier.padding(horizontal = 20.dp, vertical = 12.dp)) { TabNote("${state.agentName ?: "The agent"} gets each result when the command ends.") }
    }
}

@Composable
private fun BackgroundCommandRow(row: BackgroundRow, nowMs: Long) {
    val colors = TroupeTheme.colors
    val command = row.command
    val outcome = row.outcome()
    var open by rememberSaveable(command.toolCallId) { mutableStateOf(false) }
    var full by rememberSaveable(command.toolCallId + ":full") { mutableStateOf(false) }
    val lines = remember(row.output) { row.output.lineSequence().map { it.trimEnd() }.filter { it.isNotBlank() }.toList() }
    val text = command.command?.takeIf { it.isNotBlank() } ?: command.title.ifBlank { "Command" }
    val detail = row.detail(nowMs)
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 60.dp)
                .then(if (lines.isNotEmpty()) Modifier.clickable(role = Role.Button, onClickLabel = if (open) "Hide output" else "Show output") { open = !open } else Modifier)
                .semantics(mergeDescendants = true) {
                    contentDescription = "$text, ${outcome.word}, $detail"
                    if (lines.isNotEmpty()) stateDescription = if (open) "Expanded" else "Collapsed"
                }
                .padding(horizontal = 14.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(18.dp), contentAlignment = Alignment.Center) {
                when (outcome) {
                    CommandOutcome.Running -> CometSpinner(size = 13.dp)
                    CommandOutcome.Passed -> Icon(TroupeIcons.CircleCheck, contentDescription = null, tint = colors.success, modifier = Modifier.size(18.dp))
                    CommandOutcome.Failed -> Icon(TroupeIcons.XCircle, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(18.dp))
                    CommandOutcome.Ended -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                }
            }
            Column(Modifier.weight(1f)) {
                Text(text, style = TroupeTheme.typography.code, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(detail, style = TroupeTheme.typography.sheetRowSubtitle.copy(fontFeatureSettings = "tnum"), color = colors.mutedForeground, maxLines = 1)
            }
            if (lines.isNotEmpty()) DisclosureChevron(open, size = 16.dp, tint = colors.mutedForeground)
        }
        ChatCollapse(open) {
            Column(Modifier.fillMaxWidth().padding(start = 44.dp, end = 14.dp, bottom = 10.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val shown = if (full) lines else lines.takeLast(BACKGROUND_TAIL_LINES)
                Box(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(max = if (full) 320.dp else 120.dp)
                        .background(colors.background, RoundedCornerShape(10.dp))
                        .verticalScroll(rememberScrollState(), enabled = full)
                        .horizontalScroll(rememberScrollState())
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                ) {
                    Text(shown.joinToString("\n"), style = TroupeTheme.typography.code, color = colors.secondaryForeground, softWrap = false)
                }
                if (lines.size > BACKGROUND_TAIL_LINES) {
                    Row(
                        Modifier
                            .heightIn(min = 48.dp)
                            .clip(TroupeRadii.LgShape)
                            .clickable(role = Role.Button) { full = !full }
                            .padding(horizontal = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(TroupeIcons.AlignLeft, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                        Text(if (full) "Show less" else "View full log", style = TroupeTheme.typography.row, color = colors.foreground)
                    }
                }
            }
        }
    }
}
