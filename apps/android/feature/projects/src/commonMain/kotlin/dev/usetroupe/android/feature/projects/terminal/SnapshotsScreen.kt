package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeSwitch
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/** "1 terminal", "3 terminals". */
internal fun terminalCount(n: Int): String = if (n == 1) "1 terminal" else "$n terminals"

/** "dev server", "dev server and tests", "a, b and c". */
internal fun joinNames(names: List<String>): String = when (names.size) {
    0 -> ""
    1 -> names[0]
    else -> names.dropLast(1).joinToString(", ") + " and " + names.last()
}

/**
 * The screens this phone saved of the project's terminals. A row opens in place to the terminals inside,
 * what bringing them back would replace, and its two buttons. Saving is the one blue button.
 */
@Composable
fun SnapshotsScreen(
    state: SnapshotsUiState,
    onEvent: (SnapshotsEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            PageHeader(
                title = TerminalLabels.SAVED_SCREENS,
                onBack = { onEvent(SnapshotsEvent.Back) },
                line = listOfNotNull(state.projectName, "on this phone").joinToString(", "),
            )
            LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(bottom = 16.dp)) {
                item(key = "intro") {
                    RowNote(state.away ?: "The names, folders and last 1,000 lines of a project's terminals. Files, Git and chats are not in them.")
                }
                if (state.snapshots.isEmpty()) item(key = "empty") { RowNote("Nothing is saved for this project yet.") }
                items(state.snapshots, key = { it.id }) { SavedRow(it, state, onEvent) }
            }
            if (!state.readOnly) {
                TroupeButton(
                    text = TerminalLabels.SAVE_SCREENS,
                    onClick = { onEvent(SnapshotsEvent.StartSave) },
                    enabled = !state.busy && state.away == null && state.openTerminals > 0,
                    size = TroupeButtonSize.Phone,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
                )
            }
        }
        SheetHost(state.saveDraft) { SaveSheet(draft = it, busy = state.busy, onEvent = onEvent) }
        PageToast(
            toast = state.toast,
            onShown = { onEvent(SnapshotsEvent.ToastShown) },
            onAction = { onEvent(SnapshotsEvent.UndoDelete) },
            over = 64.dp,
        )
    }
}

@Composable
private fun SavedRow(snapshot: SnapshotUi, state: SnapshotsUiState, onEvent: (SnapshotsEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val expanded = state.expandedId == snapshot.id
    Column(Modifier.fillMaxWidth()) {
        ListRow(
            title = snapshot.name,
            onClick = { onEvent(SnapshotsEvent.Toggle(snapshot.id)) },
            modifier = Modifier.semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" },
            meta = snapshot.whenLabel,
            quiet = terminalCount(snapshot.terminalNames.size),
            trailing = {
                Icon(
                    if (expanded) TroupeIcons.ChevronUp else TroupeIcons.ChevronDown,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            },
        )
        if (expanded) {
            Column(Modifier.fillMaxWidth().padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd, bottom = 12.dp)) {
                Text(text = joinNames(snapshot.terminalNames), style = TerminalText.intro, color = colors.secondaryForeground)
                val replaces = !state.readOnly && state.away == null && state.openTerminals > 0
                if (replaces) {
                    RestoreWarning(state.openTerminals, state.runningNames)
                    Row(
                        Modifier.padding(top = 8.dp).fillMaxWidth().heightIn(min = 48.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(SAVE_FIRST, style = TerminalText.intro, color = colors.foreground, modifier = Modifier.weight(1f))
                        TroupeSwitch(checked = state.saveFirst, onCheckedChange = { onEvent(SnapshotsEvent.SaveFirst(it)) }, label = SAVE_FIRST)
                    }
                }
                ButtonRow(Modifier.padding(top = 8.dp)) {
                    if (!state.readOnly) {
                        TroupeButton(
                            text = "Restore",
                            onClick = { onEvent(SnapshotsEvent.Restore(snapshot.id)) },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Phone,
                            enabled = !state.busy && state.away == null,
                        )
                    }
                    TroupeButton(
                        text = "Delete",
                        onClick = { onEvent(SnapshotsEvent.Delete(snapshot.id)) },
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.Phone,
                        enabled = !state.busy,
                    )
                }
            }
        }
    }
}

private const val SAVE_FIRST = "Save the open terminals first"

/** What a restore replaces, and which running terminals it stops. */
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

/** A name for the saved screens; left empty they get the time. */
@Composable
private fun SaveSheet(draft: String, busy: Boolean, onEvent: (SnapshotsEvent) -> Unit) {
    val save = { if (!busy) onEvent(SnapshotsEvent.Save) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(SnapshotsEvent.CancelSave) },
        title = TerminalLabels.SAVE_SCREENS,
        footer = {
            ButtonRow {
                TroupeButton(
                    text = "Cancel",
                    onClick = { onEvent(SnapshotsEvent.CancelSave) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Phone,
                )
                TroupeButton(text = "Save", onClick = save, enabled = !busy, size = TroupeButtonSize.Phone)
            }
        },
    ) {
        TerminalTextField(
            value = draft,
            onValueChange = { onEvent(SnapshotsEvent.SaveDraft(it)) },
            label = "Name",
            onDone = save,
            placeholder = "Before the migration",
            autoFocus = true,
        )
    }
}
