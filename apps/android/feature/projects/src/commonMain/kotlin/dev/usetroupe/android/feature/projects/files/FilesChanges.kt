package dev.usetroupe.android.feature.projects.files

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TickBox
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.travelItem

/** Every changed file with a tick box. A tick means the file goes into the commit; a tap on the row opens its diff. */
@Composable
internal fun ChangesList(changes: ChangesUiState, canWrite: Boolean, computer: String, onEvent: (FilesEvent) -> Unit) {
    when (val phase = changes.phase) {
        LoadPhase.Loading -> PageLoading("Loading")
        LoadPhase.NoProject -> PageNote("Pick a project to see its changes.", title = "No project")
        LoadPhase.NoFolder -> NoFolderNote(computer, onEvent)
        is LoadPhase.Failed -> PageNote(phase.message, title = "Couldn't read this", action = "Try again", live = true) { onEvent(FilesEvent.Refresh) }
        LoadPhase.Ready -> when {
            changes.rows.isNotEmpty() -> ChangeRows(changes, canWrite && changes.busy == null, onEvent)
            changes.action is GitAction.Push -> PageNote("It is only on $computer until you push it.", title = "Everything is committed")
            else -> PageNote("When an agent edits a file, it shows up here.", title = "No changes")
        }
    }
}

/** The words of the GitHub tab for the same project. */
@Composable
internal fun NoFolderNote(computer: String, onEvent: (FilesEvent) -> Unit) =
    PageNote("This project has no folder on $computer.", action = "Choose another project") { onEvent(FilesEvent.OpenProjects) }

@Composable
private fun ChangeRows(changes: ChangesUiState, canTick: Boolean, onEvent: (FilesEvent) -> Unit) {
    val all = changes.tickAll.takeIf { canTick }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
        item(key = "count") {
            SectionLabel(
                "${changes.ticked} of ${changes.rows.size} in the commit",
                end = when (all) {
                    null -> null
                    Tick.Out -> "None"
                    else -> "All"
                },
                onEndClick = all?.let { tick -> { onEvent(FilesEvent.TickAll(tick)) } },
            )
        }
        items(changes.rows, key = { "file:${it.path}" }) { row ->
            ChangeRow(row, canTick = canTick && row.canTick, onEvent = onEvent, modifier = travelItem())
        }
    }
}

@Composable
private fun ChangeRow(row: ChangeRowUi, canTick: Boolean, onEvent: (FilesEvent) -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val words = listOfNotNull(
        row.name,
        row.word.label,
        row.dir.takeIf { it.isNotEmpty() }?.let { "in $it" },
        diffWords(row.added, row.removed).takeIf { it.isNotEmpty() },
        row.note,
    ).joinToString(", ")
    ListRow(
        title = row.name,
        onClick = { onEvent(FilesEvent.OpenChange(row)) },
        modifier = modifier.semantics { contentDescription = words },
        meta = diffCounts(row.added, row.removed, colors),
        strong = row.note,
        quiet = row.dir.takeIf { it.isNotEmpty() },
        leading = {
            TickBox(
                checked = row.tick != Tick.Out,
                partial = row.tick == Tick.Part,
                onCheckedChange = { onEvent(FilesEvent.TickFile(row)) },
                label = "${row.name} in the commit",
                enabled = canTick,
            )
        },
        trailing = { GitLetter(row.word) },
    )
}

@Composable
internal fun RowScope.GitLetter(word: GitWord) {
    Text(
        word.letter,
        style = TroupeTheme.typography.meta.copy(fontWeight = FontWeight.SemiBold),
        color = word.ink(TroupeTheme.colors),
        textAlign = TextAlign.Center,
        modifier = Modifier.widthIn(min = 18.dp).alignByBaseline(),
    )
}
