package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop

/**
 * One changed file's full-screen diff: every edit the chat made to it, in the order it made them,
 * with Previous and Next stepping through the chat's other changed files (mockup `d-diff`).
 *
 * The lines come from the edit tool calls' `diff` content (ACP `tool_call` / `tool_call_update`
 * `content[].type == "diff"`, `crates/troupe-protocol` `ToolCallContent::Diff`), the same source the
 * Changes list and the inline edit cards read. A restored history page carries only each change's
 * line counts (`session_payload.rs` `MaterializedToolCallSummary.diff_stat`, `content: None`), so
 * those changes count in [missing] instead of drawing lines.
 */
@Immutable
data class FileDiffUiState(
    val file: ChangedFile,
    /** One list of rows per edit with text on this phone, oldest first. */
    val edits: List<List<DiffLine>>,
    /** Edits to this file whose lines never reached this phone. */
    val missing: Int = 0,
    /** 1-based place of [file] in the chat's changed files, and how many there are. */
    val position: Int = 1,
    val total: Int = 1,
    val previous: String? = null,
    val next: String? = null,
)

sealed interface FileDiffEvent {
    data object Back : FileDiffEvent

    /** Previous or Next: show the diff of [path] instead. */
    data class Open(val path: String) : FileDiffEvent
}

/**
 * The screen. A null [state] is a file the chat has not loaded, or no longer lists. System back is
 * the navigation stack's, so the top bar's arrow is the only [FileDiffEvent.Back].
 */
@Composable
fun FileDiffScreen(path: String, state: FileDiffUiState?, onEvent: (FileDiffEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .testTag("file-diff"),
    ) {
        BackTopBar(
            title = changedFileName(path),
            subtitle = state?.file?.dir?.ifEmpty { null },
            onBack = { onEvent(FileDiffEvent.Back) },
            trailingStat = state?.file?.let { it.added to it.removed },
        )
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                state == null -> DiffNote("This file is not in the chat's changes.")
                state.edits.isEmpty() -> DiffNote(
                    if (state.file.status == ChangedFileStatus.Deleted) {
                        "This file was deleted."
                    } else {
                        "Only the line counts of this change reached this phone. Open the file on your computer to see the lines."
                    },
                )
                else -> DiffBody(state)
            }
        }
        if (state != null && state.total > 1) DiffPager(state, onEvent)
    }
}

/**
 * A detail screen's top bar: back, then the title over an optional subtitle, 56dp tall. [trailingStat]
 * puts the file's `+a −b` after the subtitle.
 */
@Composable
fun BackTopBar(
    title: String,
    subtitle: String?,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    trailingStat: Pair<Int, Int>? = null,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 4.dp)
            .hairlineBottom(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = onBack, size = 48.dp)
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(
                title,
                style = type.sheetRowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            if (subtitle != null || trailingStat != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (subtitle != null) {
                        Text(
                            subtitle,
                            style = type.sheetRowSubtitle,
                            color = colors.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                    }
                    trailingStat?.let { (added, removed) -> DiffStat(added, removed) }
                }
            }
        }
    }
}

@Composable
private fun DiffBody(state: FileDiffUiState) {
    val colors = TroupeTheme.colors
    val many = state.edits.size > 1
    LazyColumn(Modifier.fillMaxSize()) {
        itemsIndexed(state.edits) { index, lines ->
            if (many) {
                Text(
                    "Change ${index + 1} of ${state.edits.size}",
                    style = TroupeTheme.typography.code,
                    color = colors.mutedForeground,
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(colors.muted.copy(alpha = 0.5f))
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                )
            }
            Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 8.dp)) { DiffRows(lines) }
        }
        if (state.missing > 0) {
            item {
                Text(
                    if (state.missing == 1) {
                        "1 earlier change to this file has no lines on this phone."
                    } else {
                        "${state.missing} earlier changes to this file have no lines on this phone."
                    },
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                )
            }
        }
    }
}

@Composable
private fun DiffNote(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.body,
        color = TroupeTheme.colors.mutedForeground,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 48.dp),
    )
}

/** Previous · "i of n" · Next across the chat's changed files. */
@Composable
private fun DiffPager(state: FileDiffUiState, onEvent: (FileDiffEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .hairlineTop(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeButton(
            text = "Previous",
            onClick = { state.previous?.let { onEvent(FileDiffEvent.Open(it)) } },
            variant = TroupeButtonVariant.Secondary,
            enabled = state.previous != null,
            leadingIcon = TroupeIcons.ChevronLeft,
        )
        Text(
            "${state.position} of ${state.total}",
            style = TroupeTheme.typography.numeric,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            modifier = Modifier.weight(1f),
        )
        TroupeButton(
            text = "Next",
            onClick = { state.next?.let { onEvent(FileDiffEvent.Open(it)) } },
            variant = TroupeButtonVariant.Secondary,
            enabled = state.next != null,
            leadingIcon = TroupeIcons.ChevronRight,
        )
    }
}
