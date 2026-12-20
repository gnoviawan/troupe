package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.exclude
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ProjectChip
import dev.usetroupe.android.feature.projects.shell.ShellCardShape
import dev.usetroupe.android.feature.projects.shell.ShellLargeTitle
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.selectableRowFill
import dev.usetroupe.android.feature.projects.shell.shellCard

/** Recent commands the New terminal sheet offers at most. */
private const val MAX_RECENT = 4

/**
 * The Terminal tab (`e-terminals`): the project chip, the project's terminals as cards (name,
 * shell and folder, status, the last row of output in its colours), the Snapshots row and New
 * terminal above the tab bar. New terminal opens its sheet (`e-new`) over the list.
 */
@Composable
fun TerminalsScreen(
    state: TerminalListUiState,
    onEvent: (TerminalListEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    // Previews draw default text in `fg2`, as `.e-tail` does.
    val palette = remember(colors) { TerminalPalette.from(colors, foreground = colors.secondaryForeground) }
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ProjectChip(project = state.project, onClick = { onEvent(TerminalListEvent.OpenProjects) })
            }
            ShellLargeTitle(Tab.Terminal.label)
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (val phase = state.phase) {
                    TerminalListPhase.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        TroupeSpinner(size = 20.dp, tint = colors.mutedForeground)
                    }
                    TerminalListPhase.NoProject -> EmptyNote(
                        icon = TroupeIcons.FolderGit2,
                        title = "No project picked",
                        body = "Pick a project to see its terminals.",
                    )
                    is TerminalListPhase.Unavailable -> EmptyNote(
                        icon = TroupeIcons.WifiOff,
                        title = "Terminals are unavailable",
                        body = phase.message,
                    )
                    TerminalListPhase.Ready -> ReadyList(state = state, palette = palette, onEvent = onEvent)
                }
            }
            if (state.phase == TerminalListPhase.Ready && !state.readOnly) {
                Box(Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 10.dp)) {
                    TroupeButton(
                        text = TerminalLabels.NEW_TERMINAL,
                        onClick = { onEvent(TerminalListEvent.NewTerminal) },
                        variant = TroupeButtonVariant.Secondary,
                        leadingIcon = TroupeIcons.Plus,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
            tabBar()
        }
        state.newTerminal?.let { NewTerminalSheet(sheet = it, onEvent = onEvent) }
        TerminalToast(state.toast) { onEvent(TerminalListEvent.ToastShown) }
    }
}

@Composable
private fun ReadyList(state: TerminalListUiState, palette: TerminalPalette, onEvent: (TerminalListEvent) -> Unit) {
    if (state.rows.isEmpty()) {
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f).fillMaxWidth()) {
                EmptyNote(
                    icon = TroupeIcons.TerminalSquare,
                    title = "No terminals in ${state.project?.name ?: "this project"}",
                    body = if (state.readOnly) null else "A new terminal opens a shell in the project's folder.",
                )
            }
            SnapshotsRow(count = state.snapshotCount, onClick = { onEvent(TerminalListEvent.OpenSnapshots) })
        }
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 12.dp)) {
        item(key = "section") {
            Row(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Running on ${state.computerName ?: "your computer"}",
                    style = ShellText.sectionLabel,
                    color = TroupeTheme.colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).semantics { heading() },
                )
                Text(text = state.rows.size.toString(), style = ShellText.chipCount, color = TroupeTheme.colors.mutedForeground)
            }
        }
        items(state.rows, key = { it.id }) { row ->
            TerminalCard(
                row = row,
                palette = palette,
                onClick = { onEvent(TerminalListEvent.Open(row.id)) },
                modifier = Modifier.padding(start = 12.dp, end = 12.dp, bottom = 10.dp),
            )
        }
        item(key = "snapshots") {
            SnapshotsRow(count = state.snapshotCount, onClick = { onEvent(TerminalListEvent.OpenSnapshots) })
        }
    }
}

/** `.e-card`: name and status, then shell and folder, then the last row of output. */
@Composable
private fun TerminalCard(row: TerminalRowUi, palette: TerminalPalette, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxWidth()
            .shellCard()
            .clip(ShellCardShape)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
    ) {
        Row(
            Modifier.heightIn(min = 22.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = row.name,
                style = ShellText.rowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            row.status.label()?.let { StatusWord(it) }
        }
        if (row.shell != null || row.folder != null) {
            Row(
                Modifier.padding(top = 3.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                row.shell?.let { Text(text = it, style = TerminalText.boxMono, color = colors.secondaryForeground, maxLines = 1) }
                if (row.shell != null && row.folder != null) SubtitleDot()
                row.folder?.let {
                    Icon(TroupeIcons.Folder, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                    Text(text = it, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        val preview = row.preview
        if (preview != null) {
            val text = remember(preview, palette) { preview.annotated(palette) }
            if (text.isNotEmpty()) {
                val shape = RoundedCornerShape(9.dp)
                Text(
                    text = text,
                    style = TerminalText.footMono,
                    color = colors.secondaryForeground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .padding(top = 10.dp)
                        .fillMaxWidth()
                        .background(colors.background, shape)
                        .border(TroupeHairline.Thin, colors.border, shape)
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    }
}

/** The Snapshots row: a camera tile, the count saved on this phone, a chevron. */
@Composable
private fun SnapshotsRow(count: Int, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .padding(start = 12.dp, end = 12.dp, top = 2.dp)
            .fillMaxWidth()
            .shellCard()
            .clip(ShellCardShape)
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LeadTile(TroupeIcons.Camera)
        Column(Modifier.weight(1f)) {
            Text(text = TerminalLabels.SNAPSHOTS, style = ShellText.rowTitle, color = colors.foreground, maxLines = 1)
            Text(
                text = if (count == 0) "None saved yet" else "$count saved on this phone",
                style = ShellText.meta,
                color = colors.mutedForeground,
                maxLines = 1,
            )
        }
        Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
    }
}

/** `.row .lead`: a 32dp `secondary` tile with an 18dp icon. */
@Composable
internal fun LeadTile(icon: ImageVector) {
    val colors = TroupeTheme.colors
    Box(
        Modifier.size(32.dp).shellCard(RoundedCornerShape(9.dp), colors.secondary),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
    }
}

/** An honest empty state: a muted tile, what is missing, and what to do. */
@Composable
internal fun EmptyNote(icon: ImageVector, title: String, body: String?, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(modifier.fillMaxSize().padding(horizontal = 32.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(
                Modifier.padding(bottom = 8.dp).size(56.dp).shellCard(RoundedCornerShape(16.dp), colors.secondary),
                contentAlignment = Alignment.Center,
            ) {
                Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(26.dp))
            }
            Text(text = title, style = ShellText.barTitle, color = colors.foreground, textAlign = TextAlign.Center)
            if (body != null) {
                Text(text = body, style = TroupeTheme.typography.body, color = colors.mutedForeground, textAlign = TextAlign.Center)
            }
        }
    }
}

/**
 * `e-new`: what to run (the shell, or a command typed here before), an optional name, and Open
 * terminal with a line that says exactly what will run where. System back dismisses it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NewTerminalSheet(sheet: NewTerminalUi, onEvent: (TerminalListEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val open = { if (!sheet.opening) onEvent(TerminalListEvent.NewOpen) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(TerminalListEvent.NewDismiss) },
        title = TerminalLabels.NEW_TERMINAL,
        // The name field brings the keyboard up: the sheet sits on it (the sheet pads the nav bar itself).
        modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
        bodySpacing = 8.dp,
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
            TroupeButton(onClick = open, modifier = Modifier.fillMaxWidth()) {
                if (sheet.opening) {
                    TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
                } else {
                    Icon(TroupeIcons.TerminalSquare, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
                }
                Text(text = TerminalLabels.OPEN_TERMINAL, style = LocalTextStyle.current, color = LocalContentColor.current, maxLines = 1)
            }
            sheet.error?.let {
                Text(
                    text = it,
                    style = ShellText.meta,
                    color = colors.destructive,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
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
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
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
