package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.hairlineBottom
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap
import kotlin.math.roundToInt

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
    /** One list of hunks per edit with text on this phone, oldest first. */
    val edits: List<List<DiffHunk>>,
    /** What stands over each of [edits]; without them they are numbered, and one alone has no line of its own. */
    val labels: List<String> = emptyList(),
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
 * the navigation stack's, so the top bar's arrow is the only [FileDiffEvent.Back]. Long lines wrap
 * until the top bar's toggle turns wrapping off; then the code column scrolls sideways as one.
 */
@Composable
fun FileDiffScreen(
    path: String,
    state: FileDiffUiState?,
    onEvent: (FileDiffEvent) -> Unit,
    initialWrap: Boolean = true,
) {
    val colors = TroupeTheme.colors
    var wrap by rememberSaveable { mutableStateOf(initialWrap) }
    val hasLines = state != null && state.edits.isNotEmpty()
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
            trailing = if (hasLines) {
                { WrapToggle(wrap) { wrap = it } }
            } else {
                null
            },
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
                else -> DiffBody(path, state, wrap)
            }
        }
        if (state != null && state.total > 1) DiffPager(state, onEvent)
    }
}

/**
 * A detail screen's top bar: back, then the title over an optional subtitle, 56dp tall. [trailingStat]
 * puts the file's `+a −b` after the subtitle; [trailing] sits at the end of the bar.
 */
@Composable
fun BackTopBar(
    title: String,
    subtitle: String?,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    trailingStat: Pair<Int, Int>? = null,
    trailing: (@Composable () -> Unit)? = null,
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
        Column(Modifier.weight(1f).padding(end = if (trailing == null) 12.dp else 0.dp)) {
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
                    if (subtitle != null && trailingStat != null) {
                        Text("·", style = type.sheetRowSubtitle, color = colors.mutedForeground.copy(alpha = 0.5f))
                    }
                    trailingStat?.let { (added, removed) -> DiffStat(added, removed) }
                }
            }
        }
        trailing?.invoke()
    }
}

/** The wrap toggle: the neutral keycap while lines wrap. */
@Composable
private fun WrapToggle(wrap: Boolean, onWrap: (Boolean) -> Unit) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(TroupeTouch.Target)
            .toggleable(
                value = wrap,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Switch,
                onValueChange = onWrap,
            )
            .semantics { contentDescription = "Wrap lines" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(TroupeTouch.Floor)
                .then(if (wrap) Modifier.keycap(TroupeRadii.XlShape) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                TroupeIcons.AlignLeft,
                contentDescription = null,
                tint = if (wrap) colors.foreground else colors.mutedForeground,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

private val GutterPadding = 4.dp
private val SignWidth = 16.dp
private val CodeEndPadding = 8.dp

/** A wrapped line's continuation hangs this many characters past its own indent, at most [MAX_HANG]. */
private const val HANG = 2
private const val MAX_HANG = 12

private sealed interface DiffItem {
    val key: String

    data class Label(override val key: String, val text: String, val first: Boolean) : DiffItem

    data class Fold(override val key: String, val count: Int) : DiffItem

    data class Header(override val key: String, val hunk: DiffHunk) : DiffItem

    data class Code(override val key: String, val line: DiffLine) : DiffItem
}

/** Each edit's hunks in order; a hunk's unchanged run above it is a fold until [opened] names it. */
private fun diffItems(edits: List<List<DiffHunk>>, labels: List<String>, opened: Set<String>): List<DiffItem> = buildList {
    edits.forEachIndexed { e, hunks ->
        val label = labels.getOrNull(e) ?: "Change ${e + 1} of ${edits.size}".takeIf { edits.size > 1 }
        if (label != null) add(DiffItem.Label("e$e", label, first = e == 0))
        hunks.forEachIndexed { h, hunk ->
            val id = "e$e-h$h"
            when {
                hunk.hidden.isEmpty() -> Unit
                id in opened -> hunk.hidden.forEachIndexed { i, line -> add(DiffItem.Code("$id-x$i", line)) }
                else -> add(DiffItem.Fold(id, hunk.hidden.size))
            }
            add(DiffItem.Header("$id-@", hunk))
            hunk.lines.forEachIndexed { i, line -> add(DiffItem.Code("$id-$i", line)) }
        }
    }
}

/** What every code row shares: the mono advance, the gutter width, the `↳` mark, and the sideways scroll when not wrapping. */
private class CodeGeometry(
    val charSp: TextUnit,
    val linePx: Float,
    val gutter: Dp,
    val mark: TextLayoutResult,
    val scroll: CodeScroll?,
)

/** The code column's one sideways offset, shared by every row so the column moves as a block. */
@Stable
private class CodeScroll {
    var offset by mutableFloatStateOf(0f)
        private set

    var max = 0f
        set(value) {
            field = value
            offset = offset.coerceIn(0f, value)
        }

    val state = ScrollableState { delta ->
        val next = (offset - delta).coerceIn(0f, max)
        val used = offset - next
        offset = next
        used
    }
}

@Composable
private fun DiffBody(path: String, state: FileDiffUiState, wrap: Boolean) {
    var opened by remember(path) { mutableStateOf(emptySet<String>()) }
    val rows = remember(state.edits, state.labels, opened) { diffItems(state.edits, state.labels, opened) }
    val (longest, lastLine) = remember(state.edits) {
        var chars = 0
        var number = 0
        for (hunks in state.edits) {
            for (hunk in hunks) {
                for (line in hunk.hidden + hunk.lines) {
                    chars = maxOf(chars, line.text.length)
                    number = maxOf(number, line.oldLine ?: 0, line.newLine ?: 0)
                }
            }
        }
        chars to number
    }
    val code = TroupeTheme.typography.code
    val density = LocalDensity.current
    val measurer = rememberTextMeasurer()
    val charPx = remember(code, measurer) { measurer.measure("0".repeat(10), code).size.width / 10f }
    val mark = remember(code, measurer) { measurer.measure("↳", code) }
    val scroll = remember { CodeScroll() }
    val gutter = with(density) { (charPx * maxOf(2, lastLine.toString().length)).toDp() } + GutterPadding * 2

    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val codeColumnPx = constraints.maxWidth - with(density) { (gutter * 2 + SignWidth).toPx() }
            val maxScroll = (longest * charPx + with(density) { CodeEndPadding.toPx() } - codeColumnPx).coerceAtLeast(0f)
            SideEffect { scroll.max = maxScroll }
            val geometry = remember(density, code, charPx, gutter, mark, wrap) {
                CodeGeometry(
                    charSp = with(density) { charPx.toSp() },
                    linePx = with(density) { code.lineHeight.toPx() },
                    gutter = gutter,
                    mark = mark,
                    scroll = if (wrap) null else scroll,
                )
            }
            LazyColumn(
                Modifier.fillMaxSize().scrollable(scroll.state, Orientation.Horizontal, enabled = !wrap),
                contentPadding = PaddingValues(bottom = 8.dp),
            ) {
                items(rows, key = { it.key }, contentType = { it::class }) { item ->
                    when (item) {
                        is DiffItem.Label -> EditLabel(item)
                        is DiffItem.Fold -> FoldRow(item.count) { opened = opened + item.key }
                        is DiffItem.Header -> HunkHeader(item.hunk)
                        is DiffItem.Code -> CodeRow(item.line, geometry)
                    }
                }
                if (state.missing > 0) {
                    item(key = "missing") {
                        Text(
                            if (state.missing == 1) {
                                "1 earlier change to this file has no lines on this phone."
                            } else {
                                "${state.missing} earlier changes to this file have no lines on this phone."
                            },
                            style = TroupeTheme.typography.caption,
                            color = TroupeTheme.colors.mutedForeground,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun EditLabel(item: DiffItem.Label) {
    val colors = TroupeTheme.colors
    Text(
        item.text,
        style = TroupeTheme.typography.caption,
        color = colors.mutedForeground,
        modifier = Modifier
            .fillMaxWidth()
            .then(if (!item.first) Modifier.hairlineTop(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular) else Modifier)
            .padding(horizontal = 14.dp, vertical = 10.dp)
            .semantics { heading() },
    )
}

@Composable
private fun HunkHeader(hunk: DiffHunk) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = 6.dp, bottom = 2.dp)
            .background(colors.muted)
            .heightIn(min = 32.dp)
            .padding(horizontal = 14.dp)
            .clearAndSetSemantics {
                heading()
                contentDescription = hunkDescription(hunk)
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            hunk.header,
            style = TroupeTheme.typography.code,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

private fun hunkDescription(hunk: DiffHunk): String {
    val (side, start, count) = if (hunk.newCount > 0) {
        Triple("lines", hunk.newStart, hunk.newCount)
    } else {
        Triple("old lines", hunk.oldStart, hunk.oldCount)
    }
    val span = if (count == 1) "$side $start" else "$side $start to ${start + count - 1}"
    return "Changes at $span" + hunk.section?.let { ", in $it" }.orEmpty()
}

/** "N unchanged lines" between hunks; a tap shows them in place. */
@Composable
private fun FoldRow(count: Int, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = TroupeTouch.Target)
            .background(if (pressed) colors.muted.copy(alpha = 0.5f) else Color.Transparent)
            .clickable(interactionSource = interaction, indication = null, onClickLabel = "Show", role = Role.Button, onClick = onOpen)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // TroupeIcons has no unfold glyph, so two chevrons stack into one.
        Box(Modifier.size(16.dp)) {
            for ((glyph, shift) in listOf(TroupeIcons.ChevronUp to (-3).dp, TroupeIcons.ChevronDown to 3.dp)) {
                Icon(glyph, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp).offset(y = shift))
            }
        }
        Text(
            if (count == 1) "1 unchanged line" else "$count unchanged lines",
            style = TroupeTheme.typography.row,
            color = colors.mutedForeground,
        )
    }
}

/** Old and new line numbers, the `+` / `−` sign, then the code over the row's added or removed fill. */
@Composable
private fun CodeRow(line: DiffLine, geometry: CodeGeometry) {
    val colors = TroupeTheme.colors
    val code = TroupeTheme.typography.code
    val numberInk = colors.mutedForeground.copy(alpha = 0.8f)
    val (fill, sign, signInk) = when (line.type) {
        DiffLineType.Added -> Triple(colors.diffAdded.copy(alpha = 0.1f), "+", colors.diffAddedForeground)
        DiffLineType.Removed -> Triple(colors.destructive.copy(alpha = 0.1f), "−", colors.destructive)
        DiffLineType.Context -> Triple(Color.Transparent, " ", numberInk)
    }
    Row(
        Modifier
            .fillMaxWidth()
            .background(fill)
            .continuationMarks(geometry, numberInk)
            .clearAndSetSemantics { contentDescription = lineDescription(line) },
    ) {
        Gutter(line.oldLine, geometry.gutter, numberInk)
        Gutter(line.newLine, geometry.gutter, numberInk)
        Text(sign, style = code, color = signInk, textAlign = TextAlign.Center, modifier = Modifier.width(SignWidth))
        val scroll = geometry.scroll
        if (scroll == null) {
            val hang = minOf(line.text.takeWhile { it == ' ' || it == '\t' }.length + HANG, MAX_HANG)
            Text(
                line.text,
                style = code.copy(textIndent = TextIndent(restLine = geometry.charSp * hang)),
                color = colors.foreground,
                modifier = Modifier.weight(1f).padding(end = CodeEndPadding),
            )
        } else {
            Text(
                line.text,
                style = code,
                color = colors.foreground,
                softWrap = false,
                maxLines = 1,
                modifier = Modifier.weight(1f).sideways(scroll).padding(end = CodeEndPadding),
            )
        }
    }
}

@Composable
private fun Gutter(number: Int?, width: Dp, color: Color) {
    Text(
        number?.toString().orEmpty(),
        style = TroupeTheme.typography.code,
        color = color,
        textAlign = TextAlign.End,
        maxLines = 1,
        softWrap = false,
        modifier = Modifier.width(width).padding(end = GutterPadding),
    )
}

/** A `↳` in the new-line gutter beside each wrapped continuation; every row line is [CodeGeometry.linePx] tall. */
private fun Modifier.continuationMarks(geometry: CodeGeometry, color: Color): Modifier = drawBehind {
    val lines = (size.height / geometry.linePx).roundToInt()
    val x = geometry.gutter.toPx() * 2 - GutterPadding.toPx() - geometry.mark.size.width
    for (i in 1 until lines) drawText(geometry.mark, color, Offset(x, i * geometry.linePx))
}

/** Lays the content out unbounded and shifts it by the shared offset, read only when placing. */
private fun Modifier.sideways(scroll: CodeScroll): Modifier = clipToBounds().layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(minWidth = 0, maxWidth = Constraints.Infinity))
    layout(constraints.maxWidth, placeable.height) { placeable.place(-scroll.offset.roundToInt(), 0) }
}

private fun lineDescription(line: DiffLine): String {
    val text = line.text.ifBlank { "blank" }
    return when (line.type) {
        DiffLineType.Added -> "Added line ${line.newLine}: $text"
        DiffLineType.Removed -> "Removed line ${line.oldLine}: $text"
        DiffLineType.Context -> "Line ${line.newLine}: $text"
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
            .padding(horizontal = 12.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeButton(
            text = "Previous",
            onClick = { state.previous?.let { onEvent(FileDiffEvent.Open(it)) } },
            modifier = Modifier.weight(1f),
            variant = TroupeButtonVariant.Secondary,
            enabled = state.previous != null,
            leadingIcon = TroupeIcons.ChevronLeft,
        )
        Text(
            "${state.position} of ${state.total}",
            style = TroupeTheme.typography.numeric,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
        )
        TroupeButton(
            onClick = { state.next?.let { onEvent(FileDiffEvent.Open(it)) } },
            modifier = Modifier.weight(1f),
            variant = TroupeButtonVariant.Secondary,
            enabled = state.next != null,
        ) {
            Text("Next", style = LocalTextStyle.current, color = LocalContentColor.current, maxLines = 1)
            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
        }
    }
}
