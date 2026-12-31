package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderToggle
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.PageLoading
import dev.usetroupe.android.core.design.PageNote
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SearchHeader
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.feature.chat.work.plural
import dev.usetroupe.android.core.design.pressFill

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
        SearchHeader(
            query = state.query,
            onQuery = { onEvent(FileSearchEvent.Query(it)) },
            onBack = { onEvent(FileSearchEvent.Back) },
            placeholder = "Search files and text",
            label = "Search files and text",
            busy = state.searching && hasResults(state),
        )
        SearchFilters(state, onEvent)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val showFiles = state.filter != SearchFilter.Text && state.files.isNotEmpty()
            val showText = state.filter != SearchFilter.Files && state.text.isNotEmpty()
            when {
                state.error != null -> PageNote(state.error, live = true)
                state.query.isBlank() -> PageNote("Find files by name and text inside files.")
                showFiles || showText -> SearchResults(state, showFiles, showText, onEvent)
                state.searching -> PageLoading("Searching")
                else -> PageNote("Nothing matches “${state.query}”.")
            }
        }
    }
}

private fun hasResults(state: FileSearchUiState): Boolean = state.files.isNotEmpty() || state.text.isNotEmpty()

private fun matchesLabel(count: Int): String = if (count == 1) "1 match" else "$count matches"

/** All, Files or Text, with how many of each, and the switch for upper and lower case. */
@Composable
private fun SearchFilters(state: FileSearchUiState, onEvent: (FileSearchEvent) -> Unit) {
    val counted = state.query.isNotBlank() && !(state.searching && !hasResults(state))
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 2.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Segment(
            options = listOf(
                SegmentOption(SearchFilter.All, "All"),
                SegmentOption(SearchFilter.Files, "Files", state.files.size.takeIf { counted }),
                SegmentOption(SearchFilter.Text, "Text", state.matchCount.takeIf { counted }),
            ),
            selected = state.filter,
            onSelect = { onEvent(FileSearchEvent.Filter(it)) },
            label = "Where to search",
            modifier = Modifier.weight(1f),
        )
        HeaderToggle(TroupeIcons.CaseSensitive, "Match case", state.matchCase) { onEvent(FileSearchEvent.ToggleMatchCase) }
    }
}

@Composable
private fun SearchResults(state: FileSearchUiState, showFiles: Boolean, showText: Boolean, onEvent: (FileSearchEvent) -> Unit) {
    val mark = matchMark()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
        if (showFiles) {
            item(key = "files-label") { SectionLabel("Files", top = 10.dp) }
            items(state.files, key = { "file:${it.path}" }) { hit ->
                val folder = folderLabel(hit.dir)
                ListRow(
                    title = markMatches(hit.name, state.query, state.matchCase, mark),
                    onClick = { onEvent(FileSearchEvent.Open(hit.path, null)) },
                    modifier = Modifier.semantics { contentDescription = listOfNotNull(hit.name, folder, hit.status?.label).joinToString(", ") },
                    quiet = hit.status?.let { statusFirst(it, folder) } ?: folder,
                )
            }
        }
        if (showText) {
            item(key = "text-label") {
                SectionLabel("Text", end = "${matchesLabel(state.matchCount)} in ${plural(state.text.size, "file")}", top = if (showFiles) 18.dp else 10.dp)
            }
            state.text.forEach { hit ->
                item(key = "text:${hit.path}") {
                    ListRow(
                        title = hit.name,
                        onClick = { onEvent(FileSearchEvent.Open(hit.path, hit.lines.firstOrNull()?.line)) },
                        modifier = Modifier.semantics { contentDescription = "${hit.name}, ${folderLabel(hit.dir)}, ${matchesLabel(hit.lines.size)}" },
                        meta = hit.lines.size.toString(),
                        quiet = folderLabel(hit.dir),
                    )
                }
                itemsIndexed(hit.lines, key = { i, _ -> "text:${hit.path}:$i" }) { _, line ->
                    MatchLineRow(line, state.query, state.matchCase, mark, onOpen = { onEvent(FileSearchEvent.Open(hit.path, line.line)) })
                }
            }
        }
        if (state.truncated) item(key = "truncated") { RowNote("Showing the first results.") }
    }
}

@Composable
private fun MatchLineRow(line: SearchLineUi, query: String, matchCase: Boolean, mark: SpanStyle, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onOpen)
            .pressFill()
            .semantics { contentDescription = "Line ${line.line}: ${line.text.trim()}" }
            .heightIn(min = TroupeTouch.Floor)
            .padding(start = TroupeLayout.TextEdge, end = TroupeLayout.RowEnd),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            line.line.toString(),
            style = GitText.lineNumber,
            color = colors.mutedForeground,
            maxLines = 1,
            modifier = Modifier.widthIn(min = 28.dp),
        )
        Text(
            markMatches(line.text, query, matchCase, mark),
            style = GitText.codeRow,
            color = colors.secondaryForeground,
            maxLines = 1,
            softWrap = false,
            modifier = Modifier.weight(1f).fadeEnd(),
        )
    }
}
