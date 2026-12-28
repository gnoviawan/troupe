package dev.usetroupe.android.feature.projects.github

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshState
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.feature.projects.shell.ScopeHeader
import dev.usetroupe.android.feature.projects.shell.ScopeUi
import dev.usetroupe.android.feature.projects.shell.TabNote

/**
 * The GitHub tab: the header with search and the dots, the segment, then flat rows. What narrows the
 * list sits behind the dots and is said in one line over it. With no list there is one sentence and one
 * button. System back closes a sheet first, then the search.
 */
@Composable
fun GithubHomeScreen(
    state: GithubHomeUiState,
    scope: ScopeUi,
    onEvent: (GithubHomeEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    /** For pictures: the dots sheet open on this page. */
    menuOn: GithubFilterKind? = null,
) {
    // The dots menu is a view choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(menuOn != null) }
    val searching = state.listing && state.searchOpen
    BackHandler(enabled = searching) { onEvent(GithubHomeEvent.SearchOpen(false)) }
    Box(modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
            ScopeHeader(scope, onOpen = { onEvent(GithubHomeEvent.OpenProjects) }) {
                if (state.listing) {
                    HeaderAction(
                        icon = if (searching) TroupeIcons.X else TroupeIcons.Search,
                        label = if (searching) "Close search" else "Search GitHub",
                        onClick = { onEvent(GithubHomeEvent.SearchOpen(!searching)) },
                        enabled = searching || state.away == null,
                    )
                }
                HeaderAction(TroupeIcons.MoreHorizontal, "More for GitHub", onClick = { menuOpen = true })
            }
            if (searching) {
                SearchField(
                    value = state.search,
                    onValueChange = { onEvent(GithubHomeEvent.Search(it)) },
                    modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 8.dp).fillMaxWidth(),
                )
            }
            if (state.listing) {
                Segment(
                    options = GithubSegment.entries.map { SegmentOption(it, it.label) },
                    selected = state.segment,
                    onSelect = { onEvent(GithubHomeEvent.Segment(it)) },
                    label = "List",
                    modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 6.dp),
                )
            }
            Box(Modifier.weight(1f).fillMaxWidth()) { HomeBody(state, onEvent) }
            HiddenWhileTyping(tabBar)
        }
        SheetHost(menuOpen.takeIf { it }) {
            GithubMenuSheet(state = state, onDismiss = { menuOpen = false }, onEvent = onEvent, startOn = menuOn)
        }
    }
}

/** Reads the keyboard in its own scope; the tab bar steps aside while a field is typing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HiddenWhileTyping(content: @Composable () -> Unit) {
    if (!WindowInsets.isImeVisible) content()
}

/** The inline search well under the title; it takes focus when it opens. */
@Composable
private fun SearchField(value: String, onValueChange: (String) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(22.dp)
    val style = TroupeTheme.typography.field.copy(color = colors.foreground)
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    LaunchedEffect(Unit) { focus.requestFocus() }
    Row(
        modifier
            .heightIn(min = 44.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(start = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Search, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            textStyle = style,
            cursorBrush = SolidColor(colors.foreground),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
            keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 10.dp)
                .focusRequester(focus)
                .semantics { contentDescription = "Search issues and pull requests" },
            decorationBox = { inner ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) {
                        Text(text = "Search", style = style, color = colors.mutedForeground, maxLines = 1)
                    }
                    inner()
                }
            },
        )
        if (value.isNotEmpty()) {
            TroupeIconButton(
                icon = TroupeIcons.X,
                contentDescription = "Clear search",
                onClick = { onValueChange("") },
                size = 40.dp,
                iconSize = 16.dp,
                tint = colors.mutedForeground,
            )
        } else {
            Spacer(Modifier.width(14.dp))
        }
    }
}

@Composable
private fun HomeBody(state: GithubHomeUiState, onEvent: (GithubHomeEvent) -> Unit) {
    when (val body = state.body) {
        GithubHomeBody.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            TroupeSpinner(
                size = 20.dp,
                tint = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.semantics { contentDescription = "Loading" },
            )
        }
        is GithubHomeBody.Note -> Column(Modifier.fillMaxSize()) {
            OverTheList(state, onEvent)
            TabNote(
                text = body.text,
                command = body.command,
                action = body.help?.label,
                onAction = { body.help?.let { onEvent(GithubHomeEvent.Help(it)) } },
            )
        }
        is GithubHomeBody.Items -> ItemList(body, state, onEvent)
    }
}

/** What the reader has to know about the list below: how old it is, and what narrows it. */
@Composable
private fun OverTheList(state: GithubHomeUiState, onEvent: (GithubHomeEvent) -> Unit) {
    (state.away ?: state.notice)?.let { RowNote(it) }
    if (state.filterLine != null) {
        SectionLabel(
            text = state.filterLine,
            end = if (state.away == null) "Clear" else null,
            onEndClick = { onEvent(GithubHomeEvent.ClearFilters) },
            top = 8.dp,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ItemList(body: GithubHomeBody.Items, state: GithubHomeUiState, onEvent: (GithubHomeEvent) -> Unit) {
    val list = @Composable {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
            item(key = "over", contentType = "note") { Column { OverTheList(state, onEvent) } }
            body.sections.forEach { section ->
                section.title?.let { title -> item(key = "t:$title", contentType = "label") { SectionLabel(title) } }
                items(section.rows, key = { it.key }, contentType = { "row" }) { row ->
                    ItemRow(row, away = state.away != null, onClick = { onEvent(GithubHomeEvent.Open(row)) })
                }
            }
        }
    }
    if (state.away != null) {
        list()
        return
    }
    val pull = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = state.refreshing,
        onRefresh = { onEvent(GithubHomeEvent.Refresh) },
        modifier = Modifier.fillMaxSize(),
        state = pull,
        indicator = { PullIndicator(state = pull, refreshing = state.refreshing) },
    ) { list() }
}

@Composable
private fun ItemRow(row: GithubRowUi, away: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val number = "#${row.number}"
    ListRow(
        title = row.title,
        onClick = onClick,
        // Its words follow in the row, so the mark needs none for a screen reader.
        mark = when (row.checks) {
            ChecksTone.Passed -> RowMark.Glyph(TroupeIcons.Check, colors.success)
            ChecksTone.Failed -> RowMark.Glyph(TroupeIcons.AlertCircle, colors.destructive)
            ChecksTone.Running -> if (away) null else RowMark.Spinner()
            null -> null
        },
        weight = if (row.old) RowWeight.Old else RowWeight.Live,
        meta = row.time,
        strong = if (row.old) null else number,
        quiet = if (row.old) listOfNotNull(number, row.words).joinToString("  ") else remember(row, colors) { row.quiet(colors.destructive) },
    )
}

/** "Review asked, Checks failed", the failure in [failed]. */
internal fun GithubRowUi.quiet(failed: Color): AnnotatedString? {
    if (words == null && checks == null) return null
    return buildAnnotatedString {
        words?.let(::append)
        checks?.let { tone ->
            if (words != null) append(", ")
            withStyle(if (tone == ChecksTone.Failed) SpanStyle(color = failed) else SpanStyle()) { append(tone.words) }
        }
    }
}

/** A small round badge that fades in with the pull and spins while the list refreshes. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BoxScope.PullIndicator(state: PullToRefreshState, refreshing: Boolean) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .align(Alignment.TopCenter)
            .padding(top = 8.dp)
            .graphicsLayer {
                val shown = if (refreshing) 1f else state.distanceFraction.coerceIn(0f, 1f)
                alpha = shown
                translationY = (shown - 1f) * 16.dp.toPx()
            }
            .size(32.dp)
            .background(colors.popover, TroupeRadii.Full)
            .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
        contentAlignment = Alignment.Center,
    ) {
        if (refreshing) {
            TroupeSpinner(size = 16.dp, tint = colors.mutedForeground, modifier = Modifier.semantics { contentDescription = "Refreshing" })
        } else {
            Icon(
                TroupeIcons.RefreshCw,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(16.dp).graphicsLayer { rotationZ = state.distanceFraction * 180f },
            )
        }
    }
}
