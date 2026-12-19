package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePhoneModal
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState

/** The status sheet body: 8dp sides, nothing on top, no gap (`StatusChip.tsx:306`). */
private val StatusSheetBodyPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 0.dp)

/** Phone list cap: min(360dp, 55% of the window) (`ChatStatusChips.tsx:287`); 360dp here. */
private val StatusListMaxHeight = 360.dp

/**
 * The chat's work chrome around the chat column: the plan bar on top, the status rail floating
 * 12dp from the top right of the body, and the rail's phone sheets over everything
 * (`AgentChatPanel.tsx`, `ChatStatusChips.tsx`). [content] is the rest of the column (transcript
 * and composer); work rows inside it read [LocalWorkEnvironment].
 *
 * [initialSheet] opens a sheet on first composition (previews and screenshots).
 */
@Composable
fun ChatWorkScreen(
    state: ChatWorkUiState,
    onEvent: (WorkEvent) -> Unit,
    modifier: Modifier = Modifier,
    initialSheet: StatusKind? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    var openSheet by rememberSaveable { mutableStateOf(initialSheet) }
    val environment = remember(state, onEvent) { state.environment(onEvent) }
    val rail = state.rail
    val segments = railSegments(rail, openSheet)

    // A sheet whose segment went away closes (`ChatStatusChips.tsx:489-494`).
    LaunchedEffect(segments.map { it.kind }) {
        if (openSheet != null && segments.none { it.kind == openSheet }) openSheet = null
    }
    LaunchedEffect(openSheet) {
        if (openSheet == StatusKind.Changes) onEvent(WorkEvent.ChangesSeen)
    }

    CompositionLocalProvider(LocalWorkEnvironment provides environment) {
        Box(modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize()) {
                PlanPanel(state.plan)
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    Column(Modifier.fillMaxSize(), content = content)
                    StatusRail(
                        segments = segments,
                        openSheet = openSheet,
                        onOpen = { kind -> openSheet = if (openSheet == kind) null else kind },
                        hidden = rail.hidden,
                        modifier = Modifier.align(Alignment.TopEnd).padding(top = 12.dp, end = 12.dp),
                    )
                    val live = if (rail.hidden) "" else railLiveStatus(rail)
                    if (live.isNotEmpty()) {
                        Box(Modifier.size(0.dp).semantics { liveRegion = LiveRegionMode.Polite; contentDescription = live })
                    }
                }
            }
            StatusSheets(state, openSheet, onClose = { openSheet = null }, onEvent = onEvent)
        }
    }
}

@Composable
private fun StatusSheets(state: ChatWorkUiState, openSheet: StatusKind?, onClose: () -> Unit, onEvent: (WorkEvent) -> Unit) {
    val rail = state.rail
    // Keep the last kind while the sheet animates out.
    var shown by remember { mutableStateOf(openSheet ?: StatusKind.Subagents) }
    if (openSheet != null) shown = openSheet
    TroupeMobileSheet(
        visible = openSheet != null,
        onDismissRequest = onClose,
        title = shown.title,
        bodyPadding = StatusSheetBodyPadding,
        bodySpacing = 0.dp,
    ) { _ ->
        when (shown) {
            StatusKind.Subagents -> SubagentsSheetBody(rail, onClose, onEvent)
            StatusKind.Background -> BackgroundSheetBody(rail.backgroundCommands, state.nowMs, onClose, onEvent)
            StatusKind.Changes -> ChangesPanel(
                changes = rail.changes,
                onEvent = { event ->
                    when (event) {
                        is WorkEvent.OpenChangedFile, WorkEvent.OpenGit -> onClose()
                        else -> Unit
                    }
                    onEvent(event)
                },
            )
        }
    }
}

/** 2a. Subagents: count summary, the background wait note, rows with a Stop square (`ChatStatusChips.tsx:103-153`). */
@Composable
private fun SubagentsSheetBody(rail: StatusRailUiState, onClose: () -> Unit, onEvent: (WorkEvent) -> Unit) {
    var confirmStop by remember { mutableStateOf<SubagentRowState?>(null) }
    val counts = countSubagents(rail.subagents.map { it.status })
    StatusPanelHeader(subagentCountSummary(counts))
    subagentWaitingLabel(rail.waitingBackground)?.let { StatusPanelNote(it) }
    val siblings = rail.subagents.map { it.toolCallId }
    Column(
        Modifier.fillMaxWidth().heightIn(max = StatusListMaxHeight).verticalScroll(rememberScrollState()),
    ) {
        rail.subagents.forEach { row ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                SubagentRow(
                    row = row,
                    onOpen = {
                        onClose()
                        onEvent(WorkEvent.OpenSubagent(row.toolCallId, siblings))
                    },
                    popover = true,
                    modifier = Modifier.weight(1f),
                )
                if (row.canStop) SubagentRowStop(row.title, row.stopping, onStop = { confirmStop = row })
            }
        }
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

/** 2b. Background: "1 running, 2 ended", the rows, and the note while any runs (`ChatStatusChips.tsx:155-197`). */
@Composable
private fun BackgroundSheetBody(commands: List<BackgroundCommand>, nowMs: Long, onClose: () -> Unit, onEvent: (WorkEvent) -> Unit) {
    val running = commands.count { it.state == BackgroundCommandState.Running }
    StatusPanelHeader(backgroundSummary(running, commands.size - running))
    Column(
        Modifier.fillMaxWidth().heightIn(max = StatusListMaxHeight).verticalScroll(rememberScrollState()),
    ) {
        commands.forEach { command ->
            BackgroundCommandRow(command, nowMs, onOpen = {
                onClose()
                onEvent(WorkEvent.RevealToolCall(command.toolCallId))
            })
        }
    }
    if (running > 0) StatusPanelNote("The agent gets each result when the command ends.")
}

/**
 * One background command: the terminal well with its mark, title over the command, the status
 * icon (the word is screen-reader only on a phone), elapsed and a chevron
 * (`BackgroundCommandRow.tsx:26-62`).
 */
@Composable
fun BackgroundCommandRow(command: BackgroundCommand, nowMs: Long, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val interaction = remember { MutableInteractionSource() }
    val running = command.state == BackgroundCommandState.Running
    val title = command.title.ifBlank { "Command" }
    val word = if (running) "Running" else "Ended"
    val elapsed = ((command.endedAtMs ?: nowMs) - command.startedAtMs).coerceAtLeast(0)
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = ChatRowMinHeight)
            .background(pressFill(interaction), TroupeRadii.LgShape)
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = "$title, $word" }
            .padding(horizontal = 10.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(32.dp)) {
            Box(
                Modifier.size(32.dp).border(1.dp, colors.border, TroupeRadii.Full).background(colors.muted, TroupeRadii.Full),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.TerminalSquare, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
            Box(
                Modifier
                    .align(Alignment.BottomEnd)
                    .offset(x = 4.dp, y = 4.dp)
                    .size(14.dp)
                    .background(colors.popover, TroupeRadii.Full)
                    .padding(2.dp)
                    .background(if (running) colors.popover else colors.mutedForeground, TroupeRadii.Full),
                contentAlignment = Alignment.Center,
            ) {
                if (running) CometSpinner(size = 10.dp)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = type.row.copy(fontWeight = FontWeight.Medium), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val line = command.command
            if (!line.isNullOrBlank()) {
                Text(line, style = type.code, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (running) {
            CometSpinner(size = 14.dp)
        } else {
            Icon(TroupeIcons.Check, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        }
        Text(
            formatSubagentElapsed(elapsed),
            style = type.numeric,
            color = colors.mutedForeground,
            textAlign = TextAlign.End,
            maxLines = 1,
            modifier = Modifier.widthIn(min = 40.dp),
        )
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
    }
}
