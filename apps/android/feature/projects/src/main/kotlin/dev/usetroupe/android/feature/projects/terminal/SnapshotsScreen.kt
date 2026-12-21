package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PopoverAnchor
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupePopover
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.popoverAnchor
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.shell.ShellCardShape
import dev.usetroupe.android.feature.projects.shell.ShellHairline
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.shellCard

/** "1 terminal", "3 terminals". */
internal fun terminalCount(n: Int): String = if (n == 1) "1 terminal" else "$n terminals"

/** "dev server", "dev server and tests", "a, b and c". */
internal fun joinNames(names: List<String>): String = when (names.size) {
    0 -> ""
    1 -> names[0]
    else -> names.dropLast(1).joinToString(", ") + " and " + names.last()
}

/**
 * `e-snapshots`: what a snapshot keeps, that snapshots stay on this phone, and the saved ones. A
 * row opens to the terminals inside, what a restore would replace, and Restore. Save snapshot is
 * the one blue button.
 */
@Composable
fun SnapshotsScreen(
    state: SnapshotsUiState,
    onEvent: (SnapshotsEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val menuAnchor = remember { PopoverAnchor() }
    var menuFor by remember { mutableStateOf<String?>(null) }
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            TerminalTopBar(title = "Snapshots", onBack = { onEvent(SnapshotsEvent.Back) }) {
                state.projectName?.let {
                    Text(text = it, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    SubtitleDot()
                }
                Text(text = "on this phone", style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            }
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(bottom = 16.dp)) {
                item(key = "intro") {
                    Text(
                        text = "A snapshot saves this project's terminals: their names, folders and the last 1,000 lines " +
                            "of output. Files, Git and chats are not saved.",
                        style = TerminalText.intro,
                        color = colors.secondaryForeground,
                        modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 12.dp),
                    )
                }
                item(key = "banner") {
                    Row(
                        Modifier
                            .padding(start = 12.dp, end = 12.dp, bottom = 8.dp)
                            .fillMaxWidth()
                            .shellCard(RoundedCornerShape(14.dp), colors.secondary)
                            .padding(horizontal = 12.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(TroupeIcons.Smartphone, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
                        Text(
                            text = "Snapshots stay on this phone. Ones saved on other devices are not listed here.",
                            style = TerminalText.intro,
                            color = colors.foreground,
                        )
                    }
                }
                if (state.snapshots.isEmpty()) {
                    item(key = "empty") {
                        Column(
                            Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 40.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(text = "No snapshots yet", style = ShellText.barTitle, color = colors.foreground, textAlign = TextAlign.Center)
                            Text(
                                text = "Save one to bring this project's terminals back later.",
                                style = TroupeTheme.typography.body,
                                color = colors.mutedForeground,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }
                } else {
                    item(key = "section") {
                        Text(
                            text = if (state.snapshots.size == 1) "1 snapshot" else "${state.snapshots.size} snapshots",
                            style = ShellText.sectionLabel,
                            color = colors.mutedForeground,
                            modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 6.dp),
                        )
                    }
                    item(key = "snapshots") {
                        Column(Modifier.padding(horizontal = 12.dp).fillMaxWidth().shellCard().clip(ShellCardShape)) {
                            state.snapshots.forEachIndexed { index, snapshot ->
                                key(snapshot.id) {
                                    if (index > 0) ShellHairline(start = 58.dp)
                                    SnapshotRow(
                                        snapshot = snapshot,
                                        state = state,
                                        menuAnchor = menuAnchor,
                                        onMenu = { menuFor = snapshot.id },
                                        onEvent = onEvent,
                                    )
                                }
                            }
                        }
                    }
                }
            }
            Box(
                Modifier
                    .fillMaxWidth()
                    .background(colors.background)
                    .hairlineTop(colors.border)
                    .padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
            ) {
                TroupeButton(
                    text = "Save snapshot",
                    onClick = { onEvent(SnapshotsEvent.StartSave) },
                    enabled = !state.busy,
                    leadingIcon = TroupeIcons.Camera,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
        TroupePopover(visible = menuFor != null, anchor = menuAnchor, onDismissRequest = { menuFor = null }, width = 200.dp) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(6.dp))
                    .clickable(role = Role.Button) {
                        menuFor?.let { onEvent(SnapshotsEvent.Delete(it)) }
                        menuFor = null
                    }
                    .heightIn(min = 44.dp)
                    .padding(horizontal = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(TroupeIcons.Trash2, contentDescription = null, tint = colors.destructive, modifier = Modifier.size(16.dp))
                Text(text = "Delete", style = TroupeTheme.typography.row, color = colors.destructive)
            }
        }
        state.saveDraft?.let { SaveSheet(draft = it, busy = state.busy, onEvent = onEvent) }
        TerminalToast(state.toast) { onEvent(SnapshotsEvent.ToastShown) }
    }
}

/**
 * One snapshot in the shared card (`.list`): its name, when and how many terminals; open, the
 * terminals inside, the restore warning, Save first, Restore and the ⋯ menu.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SnapshotRow(
    snapshot: SnapshotUi,
    state: SnapshotsUiState,
    menuAnchor: PopoverAnchor,
    onMenu: () -> Unit,
    onEvent: (SnapshotsEvent) -> Unit,
) {
    val colors = TroupeTheme.colors
    val expanded = state.expandedId == snapshot.id
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button) { onEvent(SnapshotsEvent.Toggle(snapshot.id)) }
                .semantics(mergeDescendants = true) { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                .heightIn(min = 60.dp)
                .padding(horizontal = 14.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LeadTile(TroupeIcons.Camera)
            Column(Modifier.weight(1f)) {
                Text(text = snapshot.name, style = ShellText.rowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(text = snapshot.whenLabel, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
                    SubtitleDot()
                    Text(text = terminalCount(snapshot.terminalNames.size), style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
                }
            }
            Icon(
                if (expanded) TroupeIcons.ChevronUp else TroupeIcons.ChevronDown,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(18.dp),
            )
        }
        if (expanded) {
            Column(Modifier.fillMaxWidth().padding(start = 14.dp, end = 14.dp, bottom = 12.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    snapshot.terminalNames.forEach { name ->
                        Row(
                            Modifier
                                .height(26.dp)
                                .background(colors.muted, RoundedCornerShape(7.dp))
                                .padding(horizontal = 9.dp),
                            horizontalArrangement = Arrangement.spacedBy(5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(TroupeIcons.TerminalSquare, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(13.dp))
                            Text(text = name, style = ShellText.meta, color = colors.secondaryForeground, maxLines = 1)
                        }
                    }
                }
                if (state.openTerminals > 0) RestoreWarning(state.openTerminals, state.runningNames)
                if (!state.readOnly && state.openTerminals > 0) {
                    Row(
                        Modifier
                            .padding(top = 10.dp)
                            .fillMaxWidth()
                            .heightIn(min = 44.dp)
                            .toggleable(value = state.saveFirst, role = Role.Switch) { onEvent(SnapshotsEvent.SaveFirst(it)) },
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "Save the open terminals first",
                            style = TerminalText.intro,
                            color = colors.foreground,
                            modifier = Modifier.weight(1f),
                        )
                        TerminalSwitch(checked = state.saveFirst)
                    }
                }
                Row(
                    Modifier.padding(top = 8.dp).fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (!state.readOnly) {
                        TroupeButton(
                            text = "Restore",
                            onClick = { onEvent(SnapshotsEvent.Restore(snapshot.id)) },
                            variant = TroupeButtonVariant.Secondary,
                            enabled = !state.busy,
                            leadingIcon = TroupeIcons.ArchiveRestore,
                            modifier = Modifier.weight(1f),
                        )
                    } else {
                        Box(Modifier.weight(1f))
                    }
                    TroupeIconButton(
                        icon = TroupeIcons.MoreHorizontal,
                        contentDescription = "More for ${snapshot.name}",
                        onClick = onMenu,
                        tint = colors.secondaryForeground,
                        modifier = Modifier.popoverAnchor(menuAnchor),
                    )
                }
            }
        }
    }
}

/** `.e-warn`: what a restore replaces, and which running terminals it stops. */
@Composable
private fun RestoreWarning(open: Int, running: List<String>) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.padding(top = 12.dp).fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Icon(
            TroupeIcons.AlertTriangle,
            contentDescription = null,
            tint = colors.warning,
            modifier = Modifier.padding(top = 1.dp).size(18.dp),
        )
        Text(
            text = buildAnnotatedString {
                append(if (open == 1) "Restoring replaces the 1 terminal open now." else "Restoring replaces the $open terminals open now.")
                if (running.isNotEmpty()) {
                    append(" ")
                    withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = colors.foreground)) { append(joinNames(running)) }
                    append(if (running.size == 1) " is running and will stop." else " are running and will stop.")
                }
            },
            style = TerminalText.intro,
            color = colors.secondaryForeground,
        )
    }
}

/** Save snapshot: a name (or the time, when left empty), Save and Cancel. */
@Composable
private fun SaveSheet(draft: String, busy: Boolean, onEvent: (SnapshotsEvent) -> Unit) {
    val save = { if (!busy) onEvent(SnapshotsEvent.Save) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(SnapshotsEvent.CancelSave) },
        title = "Save snapshot",
        // The field brings the keyboard up: the sheet sits on it (the sheet pads the nav bar itself).
        modifier = Modifier.windowInsetsPadding(WindowInsets.ime.exclude(WindowInsets.navigationBars)),
        bodySpacing = 10.dp,
    ) {
        TerminalTextField(
            value = draft,
            onValueChange = { onEvent(SnapshotsEvent.SaveDraft(it)) },
            label = "Snapshot name",
            onDone = save,
            placeholder = "Before the migration",
            autoFocus = true,
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TroupeButton(
                text = "Cancel",
                onClick = { onEvent(SnapshotsEvent.CancelSave) },
                variant = TroupeButtonVariant.Secondary,
                modifier = Modifier.weight(1f),
            )
            TroupeButton(text = "Save", onClick = save, enabled = !busy, modifier = Modifier.weight(1f))
        }
    }
}
