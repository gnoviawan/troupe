package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.feature.chat.work.plural
import dev.usetroupe.android.feature.chat.work.pressFill

/**
 * Search across the checkout (mockup `f-search`): file names first, then text inside files grouped
 * by file. The field takes focus on entry so the keyboard comes up. System back is the navigation
 * stack's; the arrow is the only [FileSearchEvent.Back].
 */
@Composable
fun FileSearchScreen(state: FileSearchUiState, onEvent: (FileSearchEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding()
            .navigationBarsPadding()
            .imePadding()
            .testTag("file-search"),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 4.dp, end = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = { onEvent(FileSearchEvent.Back) }, size = 48.dp)
            GitSearchField(
                value = state.query,
                onValueChange = { onEvent(FileSearchEvent.Query(it)) },
                placeholder = "Search files and text",
                label = "Search files and text",
                autoFocus = true,
                busy = state.searching && hasResults(state),
                modifier = Modifier.weight(1f),
            )
        }
        SearchChips(state, onEvent)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val showFiles = state.filter != SearchFilter.Text && state.files.isNotEmpty()
            val showText = state.filter != SearchFilter.Files && state.text.isNotEmpty()
            when {
                state.error != null -> GitError(state.error)
                state.query.isBlank() -> GitNote("Find files by name and text inside files")
                showFiles || showText -> SearchResults(state, showFiles, showText, onEvent)
                state.searching -> GitLoading("Searching")
                else -> GitNote("Nothing matches “${state.query}”")
            }
        }
    }
}

private fun hasResults(state: FileSearchUiState): Boolean = state.files.isNotEmpty() || state.text.isNotEmpty()

private fun matchesLabel(count: Int): String = if (count == 1) "1 match" else "$count matches"

/** All · Files n · Text n pick one (10% fill, never a tick); Match case is a separate toggle. */
@Composable
private fun SearchChips(state: FileSearchUiState, onEvent: (FileSearchEvent) -> Unit) {
    val counted = state.query.isNotBlank() && !(state.searching && !hasResults(state))
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilterChip("All", null, SearchFilter.All, state.filter, onEvent)
        FilterChip("Files", state.files.size.takeIf { counted }, SearchFilter.Files, state.filter, onEvent)
        FilterChip("Text", state.matchCount.takeIf { counted }, SearchFilter.Text, state.filter, onEvent)
        GitChip(
            text = "Aa Match case",
            on = state.matchCase,
            onClick = { onEvent(FileSearchEvent.ToggleMatchCase) },
            a11y = {
                contentDescription = "Match case"
                role = Role.Switch
                toggleableState = ToggleableState(state.matchCase)
                stateDescription = if (state.matchCase) "On" else "Off"
            },
        )
    }
}

@Composable
private fun FilterChip(label: String, count: Int?, filter: SearchFilter, current: SearchFilter, onEvent: (FileSearchEvent) -> Unit) {
    val on = filter == current
    GitChip(
        text = label,
        count = count?.toString(),
        on = on,
        onClick = { onEvent(FileSearchEvent.Filter(filter)) },
        a11y = {
            contentDescription = if (count != null) "$label, $count" else label
            role = Role.Tab
            selected = on
        },
    )
}

@Composable
private fun SearchResults(state: FileSearchUiState, showFiles: Boolean, showText: Boolean, onEvent: (FileSearchEvent) -> Unit) {
    val mark = matchMark()
    LazyColumn(Modifier.fillMaxSize()) {
        if (showFiles) {
            item(key = "files-label") { GitSectionLabel("Files") }
            itemsIndexed(state.files, key = { _, hit -> "file:${hit.path}" }) { index, hit ->
                FileHitRow(
                    hit = hit,
                    query = state.query,
                    matchCase = state.matchCase,
                    mark = mark,
                    first = index == 0,
                    last = index == state.files.lastIndex,
                    onOpen = { onEvent(FileSearchEvent.Open(hit.path, null)) },
                )
            }
        }
        if (showText) {
            item(key = "text-label") {
                GitSectionLabel("Text") {
                    Text(
                        "${matchesLabel(state.matchCount)} in ${plural(state.text.size, "file")}",
                        style = GitText.meta,
                        color = TroupeTheme.colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
            items(state.text, key = { "text:${it.path}" }) { hit ->
                TextHitCard(hit, state.query, state.matchCase, mark, onOpen = { line -> onEvent(FileSearchEvent.Open(hit.path, line)) })
            }
        }
        if (state.truncated) {
            item(key = "truncated") {
                Text(
                    "Showing the first results",
                    style = GitText.meta,
                    color = TroupeTheme.colors.mutedForeground,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
                )
            }
        }
        item(key = "end") { Spacer(Modifier.height(16.dp)) }
    }
}

/** One file-name hit: glyph, the name with the query marked, then "dir · Status". */
@Composable
private fun FileHitRow(
    hit: SearchFileHitUi,
    query: String,
    matchCase: Boolean,
    mark: SpanStyle,
    first: Boolean,
    last: Boolean,
    onOpen: () -> Unit,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val folder = folderLabel(hit.dir)
    val label = listOfNotNull(hit.name, folder, hit.status?.label).joinToString(", ")
    Row(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(first, last)
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = label }
            .then(if (first) Modifier else Modifier.hairlineTop(colors.border, TroupeHairline.Thin, startInset = 58.dp))
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GitGlyph(TroupeIcons.FileCode)
        Column(Modifier.weight(1f)) {
            Text(
                markMatches(hit.name, query, matchCase, mark),
                style = GitText.rowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    folder,
                    style = GitText.meta,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                hit.status?.let { status ->
                    GitMetaDot()
                    Text(status.label, style = GitText.meta, color = statusInk(status), maxLines = 1)
                }
            }
        }
    }
}

/** One file's text hits: a header with the match count, then a mono row per line. */
@Composable
private fun TextHitCard(hit: SearchTextHitUi, query: String, matchCase: Boolean, mark: SpanStyle, onOpen: (Int) -> Unit) {
    val colors = TroupeTheme.colors
    Column(Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp).fillMaxWidth().cardSegment()) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .semantics(mergeDescendants = true) {
                    contentDescription = "${hit.name}, ${folderLabel(hit.dir)}, ${matchesLabel(hit.lines.size)}"
                }
                .padding(horizontal = 14.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GitGlyph(TroupeIcons.FileCode)
            Column(Modifier.weight(1f)) {
                Text(hit.name, style = GitText.rowTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(folderLabel(hit.dir), style = GitText.meta, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(
                Modifier
                    .heightIn(min = 22.dp)
                    .widthIn(min = 22.dp)
                    .background(colors.muted, RoundedCornerShape(11.dp))
                    .padding(horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(hit.lines.size.toString(), style = GitText.count, color = colors.mutedForeground, maxLines = 1)
            }
        }
        hit.lines.forEach { line -> MatchLineRow(line, query, matchCase, mark, onOpen = { onOpen(line.line) }) }
    }
}

@Composable
private fun MatchLineRow(line: SearchLineUi, query: String, matchCase: Boolean, mark: SpanStyle, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onOpen)
            .semantics(mergeDescendants = true) { contentDescription = "Line ${line.line}: ${line.text.trim()}" }
            .heightIn(min = 48.dp)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            line.line.toString(),
            style = GitText.lineNumber,
            color = colors.mutedForeground,
            textAlign = TextAlign.End,
            maxLines = 1,
            modifier = Modifier.width(32.dp),
        )
        Text(
            markMatches(line.text, query, matchCase, mark),
            style = GitText.codeRow,
            color = colors.secondaryForeground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
    }
}
