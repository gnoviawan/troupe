package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop

/** Rows shown before "Show N more" (`MAX_ROWS`, `ChangesPanel.tsx:19`). */
const val CHANGES_MAX_ROWS = 4

/** The in-place discard confirm (`phase`, `ChangesPanel.tsx:207`). */
private enum class DiscardPhase { Idle, Confirm }

/** The file name a row shows: the last path segment. */
internal fun changedFileName(path: String): String = baseName(path).ifEmpty { path }

/**
 * The Changed files sheet body (`ChangesPanel.tsx`, `showTitle={false}` on a phone): this chat's
 * uncommitted files, capped at four with "Show N more" when Git is available; four skeleton rows on
 * a slow first read; the empty line; the Git status alert with "Try again"; and a footer with
 * "Discard all" (confirmed in place) and "Open in Git".
 */
@Composable
fun ChangesPanel(
    changes: ChangesUiState,
    onEvent: (WorkEvent) -> Unit,
    modifier: Modifier = Modifier,
    initialConfirm: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    var phase by rememberSaveable { mutableStateOf(if (initialConfirm) DiscardPhase.Confirm else DiscardPhase.Idle) }
    val files = changes.files
    val fileCount = files.size
    val error = changes.error
    val firstRead = changes.phase == ChangesPhase.Loading
    val showRows = fileCount > 0 && error == null
    val showEmpty = fileCount == 0 && error == null && !firstRead
    val capped = changes.gitAvailable && fileCount > CHANGES_MAX_ROWS
    val visible = if (capped) files.take(CHANGES_MAX_ROWS) else files
    val running = changes.discarding

    Column(modifier.fillMaxWidth()) {
        if (firstRead && fileCount == 0) SkeletonRows()

        if (showRows) {
            visible.forEach { file -> ChangeRow(file, onOpen = { onEvent(WorkEvent.OpenChangedFile(file.path)) }) }
            if (capped) {
                val interaction = remember { MutableInteractionSource() }
                Text(
                    text = "Show ${fileCount - CHANGES_MAX_ROWS} more",
                    style = type.row,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = ChatRowMinHeight)
                        .background(pressFill(interaction), TroupeRadii.MdShape)
                        .clickable(interactionSource = interaction, indication = null, role = Role.Button) { onEvent(WorkEvent.OpenGit) }
                        .padding(start = 32.dp, end = 10.dp, top = 12.dp, bottom = 12.dp),
                )
            }
        }

        if (showEmpty) {
            Text(
                "No uncommitted changes from this chat",
                style = type.row,
                color = colors.secondaryForeground,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 8.dp),
            )
        }

        if (error != null) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .semantics { liveRegion = LiveRegionMode.Assertive }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text("Could not read Git status.", style = type.row, color = colors.destructive)
                Text(error, style = type.row, color = colors.mutedForeground)
                TroupeButton(
                    text = "Try again",
                    onClick = { onEvent(WorkEvent.RetryGitStatus) },
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Sm,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }

        val canDiscard = changes.canDiscard
        if (showRows && phase == DiscardPhase.Idle && !running && (canDiscard || changes.gitAvailable)) {
            PanelFooter {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (canDiscard) {
                        TroupeButton(
                            onClick = { phase = DiscardPhase.Confirm },
                            variant = TroupeButtonVariant.Ghost,
                            size = TroupeButtonSize.Sm,
                            enabled = !changes.turnActive,
                            modifier = Modifier.semantics {
                                if (changes.turnActive) contentDescription = "Discard all. Stop the turn to discard"
                            },
                        ) {
                            Text("Discard all", style = type.button, color = colors.destructive.copy(alpha = if (changes.turnActive) 0.5f else 1f))
                        }
                    }
                    Spacer(Modifier.weight(1f))
                    if (changes.gitAvailable) OpenGitButton(onEvent)
                }
            }
        }

        if (showRows && (phase != DiscardPhase.Idle || running)) {
            PanelFooter {
                Column(Modifier.padding(start = 6.dp, end = 6.dp, bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        "Discard changes in ${plural(fileCount, "file")}? New files are deleted, and your own " +
                            "edits in these files go too. You can't undo this.",
                        style = type.row,
                        color = colors.foreground,
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TroupeButton(
                            text = "Cancel",
                            onClick = { phase = DiscardPhase.Idle },
                            variant = TroupeButtonVariant.Secondary,
                            size = TroupeButtonSize.Sm,
                            enabled = !running,
                        )
                        Spacer(Modifier.weight(1f))
                        TroupeButton(
                            onClick = {
                                onEvent(WorkEvent.DiscardAll(files.map { it.path }))
                                phase = DiscardPhase.Idle
                            },
                            variant = TroupeButtonVariant.Destructive,
                            size = TroupeButtonSize.Sm,
                            enabled = !running && !changes.turnActive,
                        ) {
                            if (running) {
                                TroupeSpinner(size = 12.dp, tint = colors.destructiveForeground)
                                Text("Discarding…", style = type.button, modifier = Modifier.padding(start = 6.dp))
                            } else {
                                Text("Discard ${plural(fileCount, "file")}", style = type.button)
                            }
                        }
                    }
                }
            }
        }

        if (showEmpty && changes.gitAvailable) {
            PanelFooter {
                Row { Spacer(Modifier.weight(1f)); OpenGitButton(onEvent) }
            }
        }
    }
}

@Composable
private fun OpenGitButton(onEvent: (WorkEvent) -> Unit) {
    TroupeButton(
        text = "Open in Git",
        onClick = { onEvent(WorkEvent.OpenGit) },
        variant = TroupeButtonVariant.Secondary,
        size = TroupeButtonSize.Sm,
    )
}

/** A 0.5dp hairline above, 4dp above that, 6dp padding inside (`PanelFooter`). */
@Composable
private fun PanelFooter(content: @Composable () -> Unit) {
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = 4.dp)
            .hairlineTop(TroupeTheme.colors.border, 0.5.dp)
            .padding(start = 4.dp, end = 4.dp, top = 6.dp, bottom = 2.dp),
    ) { content() }
}

/**
 * One changed file (`ChangeRow`): File icon, the name (muted when deleted, at most 70% wide), the
 * folder, and a 64dp count lane. A deleted file has nothing to open, so its row is static. The
 * 32dp web row grows to the 44dp touch floor.
 */
@Composable
private fun ChangeRow(file: ChangedFile, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val deleted = file.status == ChangedFileStatus.Deleted
    val interaction = remember { MutableInteractionSource() }
    val label = file.status?.let { "${file.path}, ${it.label}" } ?: file.path
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        // The name keeps its width up to 70% of the row (`max-w-[70%] shrink-0`); the folder takes the rest.
        val nameMax = (maxWidth - 20.dp) * 0.7f
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = ChatRowMinHeight)
                .background(if (deleted) androidx.compose.ui.graphics.Color.Transparent else pressFill(interaction), TroupeRadii.MdShape)
                .then(
                    if (deleted) {
                        Modifier
                    } else {
                        Modifier.clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
                    },
                )
                .semantics(mergeDescendants = true) { contentDescription = label }
                .padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(TroupeIcons.File, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
            Text(
                changedFileName(file.path),
                style = type.row,
                color = if (deleted) colors.mutedForeground else colors.secondaryForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = nameMax),
            )
            Text(
                file.dir,
                style = type.row,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            CountLane(file)
        }
    }
}

@Composable
private fun CountLane(file: ChangedFile) {
    val colors = TroupeTheme.colors
    val text = when {
        file.status == ChangedFileStatus.Deleted && file.removed > 0 ->
            buildAnnotatedString { withStyle(SpanStyle(color = colors.destructive)) { append("−${file.removed}") } }
        file.added > 0 || file.removed > 0 -> buildAnnotatedString {
            withStyle(SpanStyle(color = colors.diffAddedForeground)) { append("+${file.added}") }
            append(" ")
            withStyle(SpanStyle(color = colors.destructive)) { append("−${file.removed}") }
        }
        file.status == ChangedFileStatus.Renamed ->
            buildAnnotatedString { withStyle(SpanStyle(color = colors.connection)) { append("Renamed") } }
        else -> null
    }
    Text(
        text ?: buildAnnotatedString { },
        style = TroupeTheme.typography.numeric,
        textAlign = TextAlign.End,
        maxLines = 1,
        modifier = Modifier.width(72.dp),
    )
}

/** Four placeholder rows on a slow first read (`SkeletonRows`, widths 96/128/80/112). */
@Composable
private fun SkeletonRows() {
    val muted = TroupeTheme.colors.muted
    Column(Modifier.fillMaxWidth().semantics { contentDescription = "Loading changes" }) {
        listOf(96, 128, 80, 112).forEach { width ->
            Row(
                Modifier.fillMaxWidth().height(ChatRowMinHeight).padding(horizontal = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(14.dp).background(muted, TroupeRadii.SmShape))
                Box(Modifier.width(width.dp).height(10.dp).background(muted, TroupeRadii.SmShape))
                Spacer(Modifier.weight(1f))
                Box(Modifier.width(40.dp).height(10.dp).background(muted, TroupeRadii.SmShape))
            }
        }
    }
}

/** The Changes summary the web popover title shows (`ChangesPanel.tsx:286-291`). */
fun changesSummary(fileCount: Int, git: Boolean): String =
    if (git) "This chat · ${plural(fileCount, "file")}, not committed" else "This chat · ${plural(fileCount, "file")} edited"
