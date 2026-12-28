package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeToast
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ScopeHeader
import dev.usetroupe.android.feature.projects.shell.ScopeUi
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.TabNote
import dev.usetroupe.android.feature.projects.shell.selectableRowFill

/** Recent commands the New terminal sheet offers at most. */
private const val MAX_RECENT = 4

/**
 * The Terminal tab: the project's terminals as flat rows with the last line of their output, then the
 * newest screens this phone saved. New terminal is the header's plus and opens its sheet over the list.
 */
@Composable
fun TerminalsScreen(
    state: TerminalListUiState,
    scope: ScopeUi,
    onEvent: (TerminalListEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val ready = state.phase == TerminalListPhase.Ready
    Box(modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            ScopeHeader(scope, onOpen = { onEvent(TerminalListEvent.OpenProjects) }) {
                if (!state.readOnly) {
                    HeaderAction(
                        icon = TroupeIcons.Plus,
                        label = TerminalLabels.NEW_TERMINAL,
                        onClick = { onEvent(TerminalListEvent.NewTerminal) },
                        enabled = ready && state.away == null,
                    )
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (val phase = state.phase) {
                    TerminalListPhase.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        TroupeSpinner(size = 20.dp, tint = TroupeTheme.colors.mutedForeground)
                    }
                    TerminalListPhase.NoProject -> TabNote(
                        text = "Choose a project to see its terminals.",
                        action = "Choose a project",
                        onAction = { onEvent(TerminalListEvent.OpenProjects) },
                    )
                    is TerminalListPhase.Unavailable -> TabNote(phase.message)
                    TerminalListPhase.Ready -> ReadyList(state, onEvent)
                }
                TroupeToast(
                    toast = state.toast,
                    onGone = { onEvent(TerminalListEvent.ToastShown) },
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp),
                )
            }
            tabBar()
        }
        SheetHost(state.newTerminal) { NewTerminalSheet(sheet = it, onEvent = onEvent) }
    }
}

@Composable
private fun ReadyList(state: TerminalListUiState, onEvent: (TerminalListEvent) -> Unit) {
    if (state.rows.isEmpty() && state.savedCount == 0) {
        EmptyTerminals(state, onEvent)
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 12.dp)) {
        state.away?.let { words -> item(key = "away", contentType = "note") { RowNote(words) } }
        if (state.rows.isEmpty()) item(key = "none", contentType = "note") { RowNote(noTerminals(state)) }
        items(state.rows, key = { it.id }, contentType = { "terminal" }) { row ->
            TerminalRow(row, away = state.away != null, onClick = { onEvent(TerminalListEvent.Open(row.id)) })
        }
        savedScreens(state, onEvent)
    }
}

@Composable
private fun EmptyTerminals(state: TerminalListUiState, onEvent: (TerminalListEvent) -> Unit) {
    val canStart = !state.readOnly && state.away == null
    TabNote(
        text = listOfNotNull(noTerminals(state), state.away).joinToString(" "),
        action = if (canStart) TerminalLabels.NEW_TERMINAL else null,
        onAction = { onEvent(TerminalListEvent.NewTerminal) },
    )
}

private fun noTerminals(state: TerminalListUiState): String =
    "No terminal ${if (state.away == null) "is" else "was"} open in ${state.project?.name ?: "this project"}."

private fun LazyListScope.savedScreens(state: TerminalListUiState, onEvent: (TerminalListEvent) -> Unit) {
    val canSave = state.rows.isNotEmpty() && state.away == null && !state.readOnly
    if (state.savedCount == 0 && !canSave) return
    item(key = "saved", contentType = "label") {
        SectionLabel(TerminalLabels.SAVED_SCREENS, count = state.savedCount.takeIf { it > 0 })
    }
    if (state.savedCount == 0) {
        item(key = "save", contentType = "saved") {
            ListRow(title = TerminalLabels.SAVE_SCREENS, onClick = { onEvent(TerminalListEvent.SaveScreens) }, weight = RowWeight.Old)
        }
    }
    items(state.saved, key = { "saved-${it.id}" }, contentType = { "saved" }) { saved ->
        ListRow(title = saved.name, onClick = { onEvent(TerminalListEvent.OpenSaved(saved.id)) }, weight = RowWeight.Old, meta = saved.time)
    }
}

/** Green runs, a red mark ended badly, and one that ended well says so in words only. */
@Composable
private fun TerminalRow(row: TerminalRowUi, away: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    ListRow(
        title = row.name,
        onClick = onClick,
        mark = when (val status = row.status) {
            TerminalStatusUi.Connecting -> if (away) null else RowMark.Spinner("Connecting")
            TerminalStatusUi.Closing -> RowMark.Spinner("Closing")
            TerminalStatusUi.Live -> if (away) null else RowMark.Dot(colors.success, "Running")
            is TerminalStatusUi.Exited -> if (exitFailed(status.code)) RowMark.Glyph(TroupeIcons.AlertCircle, colors.destructive) else null
            is TerminalStatusUi.Ended, is TerminalStatusUi.NotOpen -> null
        },
        weight = if (row.status is TerminalStatusUi.Exited || row.status is TerminalStatusUi.Ended) RowWeight.Old else RowWeight.Live,
        meta = row.time,
        strong = row.folder,
        quiet = remember(row, colors) { row.words(colors) },
    )
}

/** How the terminal ended, in the words' own type, then its last line in the terminal's. */
internal fun TerminalRowUi.words(colors: TroupeColors): AnnotatedString? {
    val word = when (val status = status) {
        TerminalStatusUi.Connecting, TerminalStatusUi.Live -> if (lastLine == null) "No output yet" else null
        TerminalStatusUi.Closing -> "Closing"
        is TerminalStatusUi.Exited -> exitedWord(status.code)
        is TerminalStatusUi.Ended -> "Ended"
        is TerminalStatusUi.NotOpen -> when {
            status.elsewhere -> "Open on another device"
            folder == null -> "Not open on this phone"
            else -> null
        }
    }
    if (word == null && lastLine == null) return null
    val failed = (status as? TerminalStatusUi.Exited)?.let { exitFailed(it.code) } == true
    return buildAnnotatedString {
        if (word != null) withStyle(if (failed) SpanStyle(color = colors.destructive) else SpanStyle()) { append(word) }
        if (lastLine != null) {
            if (word != null) append("  ")
            withStyle(TerminalText.lastLine.toSpanStyle()) { append(lastLine) }
        }
    }
}

/**
 * What to run (the shell, or a command typed here before), an optional name, a line that says exactly
 * what will run where, and Open terminal, which stays on the screen at every text size.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NewTerminalSheet(sheet: NewTerminalUi, onEvent: (TerminalListEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val open = { if (!sheet.opening && sheet.blocked == null) onEvent(TerminalListEvent.NewOpen) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(TerminalListEvent.NewDismiss) },
        title = TerminalLabels.NEW_TERMINAL,
        bodySpacing = 8.dp,
        footer = {
            TroupeButton(onClick = open, enabled = sheet.blocked == null, size = TroupeButtonSize.Phone, modifier = Modifier.fillMaxWidth()) {
                if (sheet.opening) TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
                Text(text = TerminalLabels.OPEN_TERMINAL, style = LocalTextStyle.current, color = LocalContentColor.current)
            }
        },
    ) {
        SheetLabel("Run")
        FlowRow(
            Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            RunChip(label = "Shell", icon = TroupeIcons.TerminalSquare, mono = false, selected = sheet.run == null) {
                onEvent(TerminalListEvent.NewRun(null))
            }
            sheet.recent.take(MAX_RECENT).forEach { command ->
                RunChip(label = command, icon = TroupeIcons.History, mono = true, selected = sheet.run == command) {
                    onEvent(TerminalListEvent.NewRun(command))
                }
            }
        }
        Text(
            text = buildAnnotatedString {
                append("Name")
                withStyle(SpanStyle(fontWeight = FontWeight.Normal)) { append(" (optional)") }
            },
            style = ShellText.sectionLabel,
            color = colors.mutedForeground,
            modifier = Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, top = 6.dp),
        )
        TerminalTextField(
            value = sheet.name,
            onValueChange = { onEvent(TerminalListEvent.NewName(it)) },
            label = "Name (optional)",
            onDone = open,
            modifier = Modifier.padding(horizontal = 4.dp),
        )
        Column(Modifier.fillMaxWidth().padding(start = 4.dp, end = 4.dp, top = 8.dp)) {
            (sheet.error ?: sheet.blocked)?.let {
                Text(
                    text = it,
                    style = ShellText.meta,
                    color = if (sheet.error != null) colors.destructive else colors.foreground,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
            Text(
                text = buildAnnotatedString {
                    append("Runs ")
                    val run = sheet.run
                    if (run != null) {
                        withStyle(SpanStyle(fontFamily = PaperMonoFamily, fontSize = TerminalText.footMono.fontSize)) { append(run) }
                    } else {
                        append("the default shell")
                    }
                    sheet.folder?.let { append(" in $it") }
                    sheet.computerName?.let { append(" on $it") }
                },
                style = ShellText.meta,
                color = colors.mutedForeground,
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/** A Run choice: an edge ring, or the 10% foreground fill when picked (never a tick). */
@Composable
private fun RunChip(label: String, icon: ImageVector, mono: Boolean, selected: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(12.dp)
    val interaction = remember { MutableInteractionSource() }
    val ink = if (selected) colors.foreground else colors.mutedForeground
    Row(
        Modifier
            .heightIn(min = 44.dp)
            .clip(shape)
            .background(selectableRowFill(selected, interaction), shape)
            .border(TroupeHairline.Thin, if (selected) colors.foreground.copy(alpha = 0f) else colors.popoverEdge, shape)
            .selectable(selected = selected, interactionSource = interaction, indication = null, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 13.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = ink, modifier = Modifier.size(15.dp))
        Text(
            text = label,
            style = when {
                mono -> TerminalText.chipMono
                selected -> ShellText.chipOn
                else -> ShellText.chip
            },
            color = ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
