package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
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
private val WellShape = RoundedCornerShape(10.dp)

/** Lines of a background command's output its card shows before "View full log". */
private const val BACKGROUND_TAIL_LINES = 3

/**
 * The Work sheet: one sheet, four tabs (mockup `d-plan`, `changes`, `d-subagents`, `d-background`).
 * [sheet] says which tab is up; the screen owns it.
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
        Column(Modifier.fillMaxWidth().fillMaxHeight().navigationBarsPadding()) {
            WorkTabs(tabs, sheet.tab) { onSheet(sheet.select(it)) }
            // Opening a diff or a subagent leaves the sheet up on its tab, so back lands here
            // (mockup `d-subagent-detail`: back returns to the Subagents tab).
            when (sheet.tab) {
                WorkTab.Plan -> PlanTab(state)
                WorkTab.Changes -> ChangesTab(state.changes.files, onOpen = { path -> onEvent(WorkEvent.OpenChangedFile(path)) })
                WorkTab.Subagents -> SubagentsTab(state, subagentRow, onOpen = { id ->
                    onEvent(WorkEvent.OpenSubagent(id, state.subagents.map { it.toolCallId }))
                }, onEvent = onEvent)
                WorkTab.Background -> BackgroundTab(state)
            }
        }
    }
}

/** The segmented control: a muted track, the picked tab on a keycap (`.seg2`). */
@Composable
private fun WorkTabs(tabs: List<WorkTab>, selected: WorkTab, onSelect: (WorkTab) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .padding(bottom = 12.dp)
            .background(colors.muted, TroupeRadii.XlShape)
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        tabs.forEach { tab ->
            val on = tab == selected
            Box(
                Modifier
                    .weight(1f)
                    .height(42.dp)
                    .then(if (on) Modifier.keycap(RoundedCornerShape(9.dp)) else Modifier)
                    .clip(RoundedCornerShape(9.dp))
                    .clickable(role = Role.Tab) { onSelect(tab) }
                    .semantics { this.selected = on },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    tab.title,
                    style = TroupeTheme.typography.row.copy(fontWeight = FontWeight.Medium),
                    color = if (on) colors.foreground else colors.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                )
            }
        }
    }
}

/** A tab's body: scrolls, 16dp sides. */
@Composable
private fun TabBody(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 16.dp),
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

/** A 40dp well holding the row's glyph. */
@Composable
private fun IconWell(icon: ImageVector) {
    val colors = TroupeTheme.colors
    Box(
        Modifier.size(40.dp).troupeShadow(TroupeTheme.shadows.control, WellShape, fill = colors.secondary),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
    }
}

// ---- Plan --------------------------------------------------------------------------------------

@Composable
private fun PlanTab(state: ChatWorkUiState) {
    val entries = state.plan
    val progress = planProgress(entries)
    TabBody {
        if (progress == null) {
            TabNote("No plan yet. When the agent writes one, its steps show here.")
            return@TabBody
        }
        TabHeader("Step ${progress.step} of ${progress.total}", "${progress.done} done")
        PlanBar(entries)
        Column(Modifier.fillMaxWidth()) {
            entries.forEach { entry -> PlanRow(entry, state) }
        }
    }
}

/** One segment per entry: settled entries full, the one in progress half, the rest empty. */
@Composable
private fun PlanBar(entries: List<PlanItem>) {
    val colors = TroupeTheme.colors
    Row(Modifier.fillMaxWidth().height(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        entries.forEach { entry ->
            val fill = when (entry.status) {
                PlanStatus.Completed, PlanStatus.Cancelled -> 1f
                PlanStatus.InProgress -> 0.45f
                PlanStatus.Pending -> 0f
            }
            Box(Modifier.weight(1f).fillMaxHeight().background(colors.muted, TroupeRadii.Full)) {
                if (fill > 0f) Box(Modifier.fillMaxWidth(fill).fillMaxHeight().background(colors.mutedForeground, TroupeRadii.Full))
            }
        }
    }
}

@Composable
private fun PlanRow(entry: PlanItem, state: ChatWorkUiState) {
    val colors = TroupeTheme.colors
    val active = entry.status == PlanStatus.InProgress
    val settled = entry.status == PlanStatus.Completed || entry.status == PlanStatus.Cancelled
    val working = state.status as? StripStatus.Working
    val detail = if (active) {
        working?.let { live ->
            val since = live.sinceMs
            val elapsed = if (since != null) formatStepDuration(LocalWorkEnvironment.current.nowMs - since) else null
            listOfNotNull(live.text, elapsed).joinToString(" · ")
        } ?: entry.detail
    } else {
        null
    }
    val cardShape = RoundedCornerShape(14.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .then(if (active) Modifier.troupeShadow(TroupeTheme.shadows.control, cardShape, fill = colors.card) else Modifier)
            .padding(horizontal = 12.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull(
                    entry.content,
                    when (entry.status) {
                        PlanStatus.Completed -> "done"
                        PlanStatus.Cancelled -> "cancelled"
                        PlanStatus.InProgress -> "in progress"
                        PlanStatus.Pending -> "to do"
                    },
                    detail,
                ).joinToString(", ")
            },
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = if (detail != null) Alignment.Top else Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(top = if (detail != null) 2.dp else 0.dp).size(20.dp), contentAlignment = Alignment.Center) {
            when (entry.status) {
                PlanStatus.Completed -> Icon(TroupeIcons.CheckCircle2, contentDescription = null, tint = colors.success, modifier = Modifier.size(20.dp))
                PlanStatus.InProgress -> CometSpinner(size = 16.dp)
                PlanStatus.Cancelled -> Icon(TroupeIcons.CircleMinus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
                PlanStatus.Pending -> Icon(TroupeIcons.Circle, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
            }
        }
        Column(Modifier.weight(1f)) {
            Text(
                entry.content,
                style = TroupeTheme.typography.body.copy(
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                    textDecoration = if (entry.status == PlanStatus.Cancelled) TextDecoration.LineThrough else null,
                ),
                color = if (settled) colors.mutedForeground else colors.foreground,
            )
            if (detail != null) {
                Text(detail, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

// ---- Changes -----------------------------------------------------------------------------------

@Composable
private fun ColumnScope.ChangesTab(files: List<ChangedFile>, onOpen: (String) -> Unit) {
    Box(Modifier.weight(1f, fill = false)) {
        TabBody {
            if (files.isEmpty()) {
                TabNote("No changes from this chat yet.")
                return@TabBody
            }
            val added = files.sumOf { it.added }
            val removed = files.sumOf { it.removed }
            Row(Modifier.padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(plural(files.size, "file"), style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.SemiBold), color = TroupeTheme.colors.foreground, modifier = Modifier.semantics { heading() })
                DiffStat(added, removed, alwaysShowAdded = true)
                Text("· from this chat", style = TroupeTheme.typography.row, color = TroupeTheme.colors.mutedForeground)
            }
            SheetCard {
                files.forEachIndexed { index, file ->
                    if (index > 0) RowDivider()
                    ChangedFileRow(file) { onOpen(file.path) }
                }
            }
            TabNote(if (files.any { it.unseen }) "Tap a file to see its diff. A blue dot marks changes you have not opened yet." else "Tap a file to see its diff.")
        }
    }
    if (files.isNotEmpty()) {
        Box(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
            TroupeButton(text = "Review all", onClick = { onOpen(files.first().path) }, modifier = Modifier.fillMaxWidth())
        }
    }
}

private fun ChangedFileStatus?.word(): String = when (this) {
    ChangedFileStatus.Added, ChangedFileStatus.Untracked -> "created"
    ChangedFileStatus.Deleted -> "deleted"
    ChangedFileStatus.Renamed -> "moved"
    else -> "edited"
}

private fun ChangedFileStatus?.icon(): ImageVector = when (this) {
    ChangedFileStatus.Added, ChangedFileStatus.Untracked -> TroupeIcons.FilePlus
    ChangedFileStatus.Deleted -> TroupeIcons.Trash2
    ChangedFileStatus.Renamed -> TroupeIcons.FolderInput
    else -> TroupeIcons.FilePen
}

@Composable
private fun ChangedFileRow(file: ChangedFile, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val name = changedFileName(file.path)
    val where = listOfNotNull(file.dir.ifEmpty { null }, file.status.word()).joinToString(" · ")
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 64.dp)
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) {
                contentDescription = listOfNotNull(
                    "${file.path}, $where",
                    "${file.added} added, ${file.removed} removed",
                    "not opened yet".takeIf { file.unseen },
                ).joinToString(", ")
            }
            .padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconWell(file.status.icon())
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(name, style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                if (file.unseen) Box(Modifier.size(7.dp).background(colors.primary, TroupeRadii.Full))
            }
            Text(where, style = TroupeTheme.typography.row, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        DiffStat(file.added, file.removed, alwaysShowAdded = true)
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
    }
}

/** The file name a changed-file row shows. */
internal fun changedFileName(path: String): String = baseName(path).ifEmpty { path }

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

@Composable
private fun BackgroundTab(state: ChatWorkUiState) {
    val rows = state.background
    TabBody {
        if (rows.isEmpty()) {
            TabNote("No commands running in the background.")
            return@TabBody
        }
        val running = rows.count { it.command.state == BackgroundCommandState.Running }
        val lead = if (running > 0) "$running running" else "${rows.size - running} done"
        TabHeader(lead, if (running > 0 && rows.size > running) "· ${rows.size - running} done" else null)
        rows.forEach { BackgroundCard(it, state.nowMs) }
        if (running > 0) TabNote("${state.agentName ?: "The agent"} gets each result when the command ends.")
    }
}

/** How an ended command did: its exit code when the agent reported one. */
private enum class Outcome(val word: String) { Running("Running"), Passed("Passed"), Failed("Failed"), Ended("Ended") }

private fun BackgroundRow.outcome(): Outcome = when {
    command.state == BackgroundCommandState.Running -> Outcome.Running
    exitCode == 0 -> Outcome.Passed
    exitCode != null -> Outcome.Failed
    else -> Outcome.Ended
}

@Composable
private fun BackgroundCard(row: BackgroundRow, nowMs: Long) {
    val colors = TroupeTheme.colors
    val command = row.command
    val outcome = row.outcome()
    var full by rememberSaveable(command.toolCallId) { mutableStateOf(false) }
    val lines = remember(row.output) { row.output.lineSequence().map { it.trimEnd() }.filter { it.isNotBlank() }.toList() }
    val time = if (outcome == Outcome.Running) {
        formatSubagentElapsed(nowMs - command.startedAtMs)
    } else {
        "${formatSubagentElapsed(nowMs - (command.endedAtMs ?: nowMs))} ago"
    }
    val title = command.title.ifBlank { "Command" }
    SheetCard {
        Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = "$title, ${outcome.word}, $time" },
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                IconWell(TroupeIcons.TerminalSquare)
                Column(Modifier.weight(1f)) {
                    Text(title, style = TroupeTheme.typography.body.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    command.command?.takeIf { it.isNotBlank() }?.let {
                        Text(it, style = TroupeTheme.typography.code, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    when (outcome) {
                        Outcome.Running -> CometSpinner(size = 14.dp)
                        Outcome.Passed -> Icon(TroupeIcons.Check, contentDescription = null, tint = colors.success, modifier = Modifier.size(16.dp))
                        Outcome.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
                        Outcome.Ended -> Box(Modifier.size(6.dp).background(colors.mutedForeground, TroupeRadii.Full))
                    }
                    Text(
                        "${outcome.word} · $time",
                        style = TroupeTheme.typography.numeric,
                        color = if (outcome == Outcome.Failed) colors.destructive else colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
            if (lines.isNotEmpty()) {
                val shown = if (full) lines else lines.takeLast(BACKGROUND_TAIL_LINES)
                Box(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(max = if (full) 320.dp else 120.dp)
                        .background(colors.muted, RoundedCornerShape(12.dp))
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
