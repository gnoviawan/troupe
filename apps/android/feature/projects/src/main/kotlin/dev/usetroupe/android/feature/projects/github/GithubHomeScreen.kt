package dev.usetroupe.android.feature.projects.github

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshState
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.design.INTER_NUMERIC_FEATURES
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeColors
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.projects.files.FilesFailed
import dev.usetroupe.android.feature.projects.files.FilesLoading
import dev.usetroupe.android.feature.projects.files.FilesNote
import dev.usetroupe.android.feature.projects.shell.CenteredNote
import dev.usetroupe.android.feature.projects.shell.MetaDot
import dev.usetroupe.android.feature.projects.shell.ProjectChip
import dev.usetroupe.android.feature.projects.shell.ProjectEntry
import dev.usetroupe.android.feature.projects.shell.ShellCardShape
import dev.usetroupe.android.feature.projects.shell.ShellHairline
import dev.usetroupe.android.feature.projects.shell.ShellSectionLabel
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.pressedRowFill
import dev.usetroupe.android.feature.projects.shell.shellCard

/**
 * The GitHub tab root (mockups `g-home`, `g-issues`, `g-signin`): the project chip, search and ⋯,
 * the large title over the repo line, the `Pull requests | Issues | Checks` segment and the filter
 * chips, then the rows, the setup card or a state. Sheets draw over the screen, topmost last, so
 * system back closes the topmost one first; with no sheet open it closes the search field.
 */
@Composable
fun GithubHomeScreen(
    state: GithubHomeUiState,
    project: ProjectEntry?,
    onEvent: (GithubHomeEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    // The ⋯ menu is a transient view choice with no effect outside this screen.
    var menuOpen by remember { mutableStateOf(false) }
    val listing = state.listing
    BackHandler(enabled = state.searchOpen) { onEvent(GithubHomeEvent.SearchOpen(false)) }
    Box(modifier.fillMaxSize().background(colors.background)) {
        Column(
            Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .imePadding(),
        ) {
            GithubAppBar(
                project = project,
                canSearch = listing,
                searchOpen = state.searchOpen,
                onEvent = onEvent,
                onMore = { menuOpen = true },
            )
            GithubTitle()
            if (state.repo != null || state.signedOut) RepoLine(repo = state.repo, signedOut = state.signedOut)
            if (listing && state.searchOpen) {
                SearchField(
                    value = state.search,
                    onValueChange = { onEvent(GithubHomeEvent.Search(it)) },
                    modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 10.dp).fillMaxWidth(),
                )
            }
            if (listing) {
                Segments(
                    current = state.segment,
                    pullCount = state.pullCount,
                    issueCount = state.issueCount,
                    onSelect = { onEvent(GithubHomeEvent.Segment(it)) },
                )
            }
            state.filters?.let { filters ->
                FilterChips(filters = filters, onOpen = { onEvent(GithubHomeEvent.OpenSheet(it)) })
            }
            state.notice?.let { FilesNote(text = it) }
            Box(Modifier.weight(1f).fillMaxWidth()) { HomeBody(state = state, onEvent = onEvent) }
            HiddenWhileTyping(tabBar)
        }
        if (menuOpen) {
            GithubMenuSheet(canOpen = state.repo != null, onDismiss = { menuOpen = false }, onEvent = onEvent)
        }
        state.sheet?.let { GithubFilterSheetView(sheet = it, onEvent = onEvent) }
    }
}

/** Reads the keyboard in its own scope; the tab bar steps aside while a field is typing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HiddenWhileTyping(content: @Composable () -> Unit) {
    if (!WindowInsets.isImeVisible) content()
}

@Composable
private fun GithubAppBar(
    project: ProjectEntry?,
    canSearch: Boolean,
    searchOpen: Boolean,
    onEvent: (GithubHomeEvent) -> Unit,
    onMore: () -> Unit,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(start = 16.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ProjectChip(project = project, onClick = { onEvent(GithubHomeEvent.OpenProjects) })
        Spacer(Modifier.weight(1f))
        if (canSearch) {
            TroupeIconButton(
                icon = if (searchOpen) TroupeIcons.X else TroupeIcons.Search,
                contentDescription = if (searchOpen) "Close search" else "Search issues and pull requests",
                onClick = { onEvent(GithubHomeEvent.SearchOpen(!searchOpen)) },
                iconSize = 20.dp,
                tint = colors.secondaryForeground,
            )
        }
        TroupeIconButton(
            icon = TroupeIcons.MoreHorizontal,
            contentDescription = "More GitHub actions",
            onClick = onMore,
            iconSize = 20.dp,
            tint = colors.secondaryForeground,
        )
    }
}

/** `.lt` with no bottom padding: the repo line sits right under it. */
@Composable
private fun GithubTitle() {
    Text(
        text = "GitHub",
        style = ShellText.largeTitle,
        color = TroupeTheme.colors.foreground,
        maxLines = 1,
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, top = 4.dp)
            .semantics { heading() },
    )
}

/** `.g-repo`: the mark and `owner/name`, then `· ● Not signed in` with a muted lamp. */
@Composable
private fun RepoLine(repo: String?, signedOut: Boolean) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 20.dp, bottom = 12.dp)
            .semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.Github, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        if (repo != null) {
            Text(
                text = repo,
                style = GithubText.repo,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (signedOut) {
            if (repo != null) MetaDot()
            Box(Modifier.size(6.dp).background(colors.mutedForeground.copy(alpha = 0.5f), TroupeRadii.Full))
            Text(text = "Not signed in", style = GithubText.repo, color = colors.mutedForeground, maxLines = 1)
        }
    }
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

/** `.seg2.g-seg`: three equal segments on a `muted` well, counts in small muted text; the current one wears the keycap. */
@Composable
private fun Segments(current: GithubSegment, pullCount: Int?, issueCount: Int?, onSelect: (GithubSegment) -> Unit) {
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, bottom = 4.dp)
            .fillMaxWidth()
            .background(TroupeTheme.colors.muted, RoundedCornerShape(12.dp))
            .padding(horizontal = 3.dp)
            .selectableGroup(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GithubSegment.entries.forEachIndexed { index, segment ->
            if (index > 0) Spacer(Modifier.width(2.dp))
            val count = when (segment) {
                GithubSegment.Pulls -> pullCount
                GithubSegment.Issues -> issueCount
                GithubSegment.Checks -> null
            }
            SegmentTab(
                label = segment.label,
                count = count,
                selected = segment == current,
                onClick = { onSelect(segment) },
            )
        }
    }
}

@Composable
private fun RowScope.SegmentTab(label: String, count: Int?, selected: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(9.dp)
    Box(
        Modifier
            .weight(1f)
            .heightIn(min = TroupeTouch.Target)
            .clickable(interactionSource = null, indication = null, role = Role.Tab, onClick = onClick)
            .semantics {
                contentDescription = if (count != null) "$label, $count" else label
                this.selected = selected
            }
            .padding(vertical = 3.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 38.dp)
                .then(if (selected) Modifier.keycap(shape) else Modifier)
                .padding(horizontal = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = label,
                style = ShellText.chipOn,
                color = if (selected) colors.foreground else colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (count != null) {
                Text(text = count.toString(), style = GithubText.segmentCount, color = colors.mutedForeground, maxLines = 1)
            }
        }
    }
}

/** `.g-chips`: `Open ▾ · Mine ▾ · Label ▾`. An active chip wears the keycap fill. */
@Composable
private fun FilterChips(filters: GithubFiltersUi, onOpen: (GithubFilterKind) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilterChip(chip = filters.state, kind = "State", onClick = { onOpen(GithubFilterKind.State) })
        FilterChip(chip = filters.assignee, kind = "Assignee", onClick = { onOpen(GithubFilterKind.Assignee) })
        FilterChip(chip = filters.label, kind = "Labels", onClick = { onOpen(GithubFilterKind.Label) })
    }
}

@Composable
private fun FilterChip(chip: GithubChipUi, kind: String, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(17.dp)
    val interaction = remember { MutableInteractionSource() }
    val pressed = pressedRowFill(interaction)
    Box(
        Modifier
            .heightIn(min = TroupeTouch.Target)
            .clickable(
                interactionSource = interaction,
                indication = null,
                onClickLabel = "Change $kind",
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = "$kind: ${chip.label}" },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .heightIn(min = 34.dp)
                .then(if (chip.active) Modifier.keycap(shape) else Modifier.background(pressed, shape))
                .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                .padding(start = 14.dp, end = 10.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = chip.label,
                style = if (chip.active) ShellText.chipOn else ShellText.chip,
                color = if (chip.active) colors.foreground else colors.mutedForeground,
                maxLines = 1,
            )
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
        }
    }
}

@Composable
private fun HomeBody(state: GithubHomeUiState, onEvent: (GithubHomeEvent) -> Unit) {
    when (val body = state.body) {
        GithubHomeBody.Loading -> FilesLoading()
        GithubHomeBody.NoProject -> CenteredNote("Open a project to see its issues and pull requests.")
        is GithubHomeBody.Failed -> FilesFailed(body.message, onRetry = { onEvent(GithubHomeEvent.Refresh) })
        is GithubHomeBody.Setup -> SetupCard(card = body.card, onEvent = onEvent)
        is GithubHomeBody.Items -> ItemList(body = body, footer = state.footer, refreshing = state.refreshing, onEvent = onEvent)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ItemList(body: GithubHomeBody.Items, footer: String?, refreshing: Boolean, onEvent: (GithubHomeEvent) -> Unit) {
    val pull = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = { onEvent(GithubHomeEvent.Refresh) },
        modifier = Modifier.fillMaxSize(),
        state = pull,
        indicator = { PullIndicator(state = pull, refreshing = refreshing) },
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 16.dp)) {
            val empty = body.empty
            if (empty != null) {
                item(key = "empty") { Box(Modifier.fillParentMaxSize()) { CenteredNote(empty) } }
            } else {
                body.sections.forEachIndexed { index, section ->
                    item(key = section.title?.let { "t:$it" } ?: "i:$index") {
                        SectionCard(section = section, onOpen = { onEvent(GithubHomeEvent.Open(it)) })
                    }
                }
                if (footer != null) item(key = "footer") { Footer(footer) }
            }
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
            .shellCard(RoundedCornerShape(16.dp), colors.popover),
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

/** A section label (when titled) over one card of rows, split by hairlines at the text column. */
@Composable
private fun SectionCard(section: GithubSectionUi, onOpen: (GithubRowUi) -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        if (section.title != null) ShellSectionLabel(section.title) else Spacer(Modifier.height(12.dp))
        Column(
            Modifier
                .padding(horizontal = 12.dp)
                .fillMaxWidth()
                .shellCard()
                .clip(ShellCardShape),
        ) {
            section.rows.forEachIndexed { index, row ->
                key(row.key) {
                    if (index > 0) ShellHairline(start = 46.dp)
                    ItemRow(row = row, onClick = { onOpen(row) })
                }
            }
        }
    }
}

/**
 * `.g-it`: the state glyph, the title on up to two lines, `#n · author · age` with the checks word
 * beside it (or under it when it does not fit), label badges, then assignees and the comment count.
 * A dim row shows a chevron instead.
 */
@Composable
private fun ItemRow(row: GithubRowUi, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = row.a11y }
            .padding(horizontal = 14.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Box(Modifier.size(width = 20.dp, height = 21.dp), contentAlignment = Alignment.Center) {
            Icon(row.glyph.icon, contentDescription = null, tint = row.glyph.ink(colors), modifier = Modifier.size(18.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(
                text = row.title,
                style = if (row.dim) GithubText.titleDim else ShellText.rowTitle,
                color = if (row.dim) colors.mutedForeground else colors.foreground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            MetaAndChecks(meta = row.meta, checks = row.checks, modifier = Modifier.padding(top = 3.dp))
            if (row.labels.isNotEmpty()) Labels(row.labels, modifier = Modifier.padding(top = 8.dp))
        }
        RowEnd(row)
    }
}

@Composable
private fun RowEnd(row: GithubRowUi) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.heightIn(min = 21.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (row.dim) {
            Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
        } else {
            if (row.assignees.isNotEmpty()) {
                Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) { row.assignees.take(2).forEach { Initials(it) } }
                Spacer(Modifier.width(6.dp))
            }
            Icon(TroupeIcons.MessageSquare, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(15.dp))
            Text(text = row.comments.toString(), style = GithubText.metaNumeric, color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/** `.g-av`: two-letter initials in a 22dp circle. */
@Composable
private fun Initials(text: String) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(22.dp)
            .background(colors.secondary, TroupeRadii.Full)
            .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = text, style = GithubText.initials, color = colors.secondaryForeground, maxLines = 1)
    }
}

/** `.g-lbl`: neutral label badges that wrap. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Labels(labels: List<String>, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(7.dp)
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        labels.forEach { label ->
            Box(
                Modifier
                    .heightIn(min = 22.dp)
                    .background(colors.secondary, shape)
                    .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                    .padding(horizontal = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(text = label, style = GithubText.label, color = colors.secondaryForeground, maxLines = 1)
            }
        }
    }
}

/** The meta line with the checks word after a dimmed dot, or on its own line under it when both do not fit. */
@Composable
private fun MetaAndChecks(meta: List<String>, checks: GithubChecksWord?, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val metaText = @Composable {
        Text(
            text = dotted(meta, colors.mutedForeground.copy(alpha = 0.5f)),
            style = ShellText.meta,
            color = colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
    if (checks == null) {
        Box(modifier) { metaText() }
        return
    }
    Layout(
        content = {
            metaText()
            MetaDot()
            ChecksWordView(checks)
        },
        modifier = modifier,
    ) { measurables, constraints ->
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val metaPlaceable = measurables[0].measure(loose)
        val dot = measurables[1].measure(loose)
        val word = measurables[2].measure(loose)
        val gap = 6.dp.roundToPx()
        val inlineWidth = metaPlaceable.width + gap + dot.width + gap + word.width
        if (inlineWidth <= constraints.maxWidth) {
            val height = maxOf(metaPlaceable.height, dot.height, word.height)
            layout(inlineWidth, height) {
                metaPlaceable.placeRelative(0, (height - metaPlaceable.height) / 2)
                dot.placeRelative(metaPlaceable.width + gap, (height - dot.height) / 2)
                word.placeRelative(metaPlaceable.width + gap + dot.width + gap, (height - word.height) / 2)
            }
        } else {
            val below = 3.dp.roundToPx()
            layout(maxOf(metaPlaceable.width, word.width), metaPlaceable.height + below + word.height) {
                metaPlaceable.placeRelative(0, 0)
                word.placeRelative(0, metaPlaceable.height + below)
            }
        }
    }
}

/** A checks result as a word: a check for passed, a destructive dot for failed, a muted spinner while running. */
@Composable
private fun ChecksWordView(word: GithubChecksWord) {
    val colors = TroupeTheme.colors
    Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
        when (word.tone) {
            ChecksTone.Passed -> Icon(TroupeIcons.Check, contentDescription = null, tint = colors.success, modifier = Modifier.size(14.dp))
            ChecksTone.Failed -> Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
            ChecksTone.Running -> TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
        }
        Text(
            text = word.text,
            style = ShellText.meta,
            color = if (word.tone == ChecksTone.Failed) colors.destructive else colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** `.g-foot`: `Updated just now · pull down to refresh`. */
@Composable
private fun Footer(text: String) {
    val colors = TroupeTheme.colors
    Text(
        text = dotted(text.split(" · "), colors.mutedForeground.copy(alpha = 0.5f)),
        style = ShellText.meta,
        color = colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 10.dp),
    )
}

/** Parts joined with a dimmed middle dot, an en space either side (the mockup's 6px gap). */
private fun dotted(parts: List<String>, dot: Color): AnnotatedString = buildAnnotatedString {
    parts.forEachIndexed { index, part ->
        if (index > 0) withStyle(SpanStyle(color = dot)) { append(" · ") }
        append(part)
    }
}

/**
 * `.g-si`: why the tab cannot list yet, in the host's words. Signed out adds the numbered steps and
 * the login command with Copy. Check again is the one primary button.
 */
@Composable
private fun SetupCard(card: GithubSetupUi, onEvent: (GithubHomeEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(bottom = 16.dp),
    ) {
        Column(
            Modifier
                .padding(start = 12.dp, end = 12.dp, top = 4.dp)
                .fillMaxWidth()
                .shellCard(RoundedCornerShape(18.dp))
                .padding(start = 18.dp, end = 18.dp, top = 20.dp, bottom = 18.dp),
        ) {
            Box(
                Modifier
                    .padding(bottom = 14.dp)
                    .size(44.dp)
                    .shellCard(RoundedCornerShape(12.dp), colors.secondary),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.Github, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(24.dp))
            }
            Text(
                text = card.title,
                style = GithubText.cardTitle,
                color = colors.foreground,
                modifier = Modifier.padding(bottom = 6.dp).semantics { heading() },
            )
            Text(text = card.body, style = ShellText.body, color = colors.secondaryForeground)
            if (card.steps.isNotEmpty()) {
                Column(Modifier.padding(top = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    card.steps.forEachIndexed { index, step -> SetupStep(number = index + 1, text = step) }
                }
            }
            card.command?.let { command ->
                CommandBox(command = command, copied = card.copied, onCopy = { onEvent(GithubHomeEvent.CopyCommand(command)) })
            }
            CheckAgainButton(
                checking = card.checking,
                onClick = { onEvent(GithubHomeEvent.CheckAgain) },
                modifier = Modifier.padding(top = 16.dp).fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun SetupStep(number: Int, text: String) {
    val colors = TroupeTheme.colors
    val code = SpanStyle(fontFamily = PaperMonoFamily, fontSize = 12.5.sp, background = colors.muted)
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier
                .size(22.dp)
                .background(colors.muted, RoundedCornerShape(7.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Text(text = number.toString(), style = GithubText.stepNumber, color = colors.mutedForeground, maxLines = 1)
        }
        Text(text = inlineCode(text, code), style = GithubText.step, color = colors.secondaryForeground, modifier = Modifier.weight(1f))
    }
}

/** Backtick-quoted runs drawn as inline code. */
private fun inlineCode(text: String, code: SpanStyle): AnnotatedString = buildAnnotatedString {
    text.split('`').forEachIndexed { index, part ->
        if (index % 2 == 1) withStyle(code) { append(part) } else append(part)
    }
}

/** `.g-cmd`: the login command in mono on a `muted` well, with Copy. */
@Composable
private fun CommandBox(command: String, copied: Boolean, onCopy: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .padding(top = 14.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(colors.muted, RoundedCornerShape(12.dp))
            .padding(start = 14.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = command,
            style = GithubText.command,
            color = colors.secondaryForeground,
            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
        )
        TroupeIconButton(
            icon = if (copied) TroupeIcons.Check else TroupeIcons.Copy,
            contentDescription = if (copied) "Command copied" else "Copy command",
            onClick = onCopy,
            tint = colors.secondaryForeground,
        )
    }
}

@Composable
private fun CheckAgainButton(checking: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    TroupeButton(onClick = onClick, modifier = modifier, enabled = !checking) {
        if (checking) {
            TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
        } else {
            Icon(TroupeIcons.RefreshCw, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
        }
        Text(
            text = if (checking) "Checking…" else "Check again",
            style = LocalTextStyle.current,
            color = LocalContentColor.current,
            maxLines = 1,
        )
    }
}

/** ⋯: Refresh and Open on GitHub. */
@Composable
private fun GithubMenuSheet(canOpen: Boolean, onDismiss: () -> Unit, onEvent: (GithubHomeEvent) -> Unit) {
    TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = "GitHub", bodySpacing = 10.dp) {
        SheetGroup {
            SheetRow(
                title = "Refresh",
                icon = TroupeIcons.RefreshCw,
                onClick = {
                    onDismiss()
                    onEvent(GithubHomeEvent.Refresh)
                },
            )
            SheetRow(
                title = "Open on GitHub",
                icon = TroupeIcons.ExternalLink,
                enabled = canOpen,
                onClick = {
                    onDismiss()
                    onEvent(GithubHomeEvent.OpenOnGithub)
                },
            )
        }
    }
}

/** An item's state glyph (docs/design/status.md "GitHub items"). */
internal val GithubGlyph.icon: ImageVector
    get() = when (this) {
        GithubGlyph.PrOpen -> TroupeIcons.GitPullRequest
        GithubGlyph.PrDraft -> TroupeIcons.GitPullRequestDraft
        GithubGlyph.PrMerged -> TroupeIcons.GitMerge
        GithubGlyph.PrClosed -> TroupeIcons.GitPullRequestClosed
        GithubGlyph.IssueOpen -> TroupeIcons.CircleDot
        GithubGlyph.IssueDone -> TroupeIcons.CircleCheck
        GithubGlyph.IssueNotPlanned -> TroupeIcons.CircleMinus
    }

/** github.com's state colours: open `success`, closed unmerged `destructive`, merged and completed `done`, the rest muted. */
internal fun GithubGlyph.ink(colors: TroupeColors): Color = when (this) {
    GithubGlyph.PrOpen, GithubGlyph.IssueOpen -> colors.success
    GithubGlyph.PrMerged, GithubGlyph.IssueDone -> colors.done
    GithubGlyph.PrClosed -> colors.destructive
    GithubGlyph.PrDraft, GithubGlyph.IssueNotPlanned -> colors.mutedForeground
}

/** Text roles the GitHub tab adds to [ShellText]. */
internal object GithubText {
    private val base = TroupeTypography.Default
    val repo: TextStyle = ShellText.chip
    val segmentCount: TextStyle = ShellText.chipCount.copy(fontWeight = FontWeight.Medium)
    val titleDim: TextStyle = ShellText.rowTitle.copy(fontWeight = FontWeight.Normal)
    val metaNumeric: TextStyle = ShellText.meta.copy(fontFeatureSettings = INTER_NUMERIC_FEATURES)
    val initials: TextStyle = base.row.copy(fontSize = 9.5.sp, lineHeight = 12.sp, fontWeight = FontWeight.SemiBold)
    val label: TextStyle = ShellText.pill
    val cardTitle: TextStyle = base.row.copy(fontSize = 18.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold)
    val step: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 20.sp)
    val stepNumber: TextStyle = base.numeric.copy(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.SemiBold)
    val command: TextStyle = base.code.copy(fontSize = 13.sp, lineHeight = 18.sp)
}
