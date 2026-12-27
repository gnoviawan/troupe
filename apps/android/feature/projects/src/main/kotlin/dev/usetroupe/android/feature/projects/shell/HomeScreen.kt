package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.graphics.vector.group
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.keycap

/**
 * The Chats tab (`#home`): the computer chip, search and the avatar; the large title; the project
 * chips; one list across projects in Needs you, Working and day sections; the composer and the
 * tab bar. With no chat yet it shows the first-day welcome instead of chips and list. The
 * keyboard lifts the composer and covers the tab bar. [banner] sits under the app bar.
 *
 * [composer] is a slot: the shared composer lives in `feature/chat`, which this module does not
 * depend on, so the app fills it. While its `@` or `/` menu is open ([composerMenuOpen]) the title
 * and the chips step aside, so the menu has room above the keyboard.
 */
@Composable
fun HomeScreen(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    composer: @Composable (Modifier) -> Unit,
    accountInitials: String?,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    banner: @Composable () -> Unit = {},
    composerMenuOpen: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val firstDay = state.loaded && state.home.firstDay
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        HomeAppBar(host = state.host, showSearch = !firstDay, accountInitials = accountInitials, onEvent = onEvent)
        // The link's own line under the computer chip (the reconnect strip), drawn by the app.
        banner()
        if (!firstDay && !composerMenuOpen) ShellLargeTitle(ShellTitles.CHATS)
        if (state.loaded && !firstDay && !composerMenuOpen) FilterChips(state.home.chips, onEvent)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                !state.loaded -> TroupeSpinner(
                    size = 20.dp,
                    tint = colors.mutedForeground,
                    modifier = Modifier.align(Alignment.Center),
                )
                firstDay -> FirstDay(state = state, onEvent = onEvent)
                else -> HomeList(home = state.home, onEvent = onEvent)
            }
        }
        AboveTheKeyboard(composer, tabBar)
    }
}

/**
 * [composer] over the tab bar, or over the keyboard once that is the taller of the two: the keyboard
 * comes up over the tab bar and takes the composer with it, without a jump. The keyboard is read
 * while measuring, so its frames compose nothing.
 */
@Composable
private fun AboveTheKeyboard(composer: @Composable (Modifier) -> Unit, tabBar: @Composable () -> Unit) {
    val keyboard = WindowInsets.ime
    Layout(contents = listOf({ composer(Modifier.padding(bottom = 8.dp)) }, tabBar)) { (composers, bars), constraints ->
        val loose = constraints.copy(minHeight = 0)
        val bar = bars.map { it.measure(loose) }
        val under = maxOf(keyboard.getBottom(this), bar.maxOfOrNull { it.height } ?: 0).coerceAtMost(constraints.maxHeight)
        val placed = composers.map { it.measure(loose.copy(maxHeight = constraints.maxHeight - under)) }
        val height = (placed.maxOfOrNull { it.height } ?: 0) + under
        layout(constraints.maxWidth, height) {
            placed.forEach { it.placeRelative(0, 0) }
            bar.forEach { it.placeRelative(0, height - it.height) }
        }
    }
}

@Composable
private fun HomeAppBar(host: HostEntry?, showSearch: Boolean, accountInitials: String?, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(start = 16.dp, end = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ComputerChip(host = host, onClick = { onEvent(ShellEvent.OpenComputers) })
        Spacer(Modifier.weight(1f))
        if (showSearch) {
            TroupeIconButton(
                icon = TroupeIcons.Search,
                contentDescription = "Search chats",
                onClick = { onEvent(ShellEvent.OpenSearch) },
                iconSize = 20.dp,
                tint = colors.secondaryForeground,
            )
        }
        AvatarButton(initials = accountInitials, onClick = { onEvent(ShellEvent.OpenSettings) })
    }
}

/** `.cchip`: the computer in use, its connection lamp and a chevron. Opens the computers sheet. */
@Composable
private fun ComputerChip(host: HostEntry?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(18.dp)
    val label = host?.let { "Computer ${it.name}, ${it.status.word}, switch computer" } ?: "No computer, switch computer"
    Box(
        Modifier
            .heightIn(min = TroupeTouch.Target)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.CenterStart,
    ) {
        Row(
            Modifier
                .heightIn(min = 36.dp)
                .widthIn(max = 220.dp)
                .shellCard(shape, colors.secondary)
                .padding(start = 10.dp, end = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ComputerLamp(host?.status)
            Text(
                text = host?.name ?: "No computer",
                style = ShellText.barChip,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        }
    }
}

/** `.lamp`: connection when online, warning when it needs the user, muted when off; a spinner while connecting. */
@Composable
private fun ComputerLamp(status: HostStatus?) {
    val colors = TroupeTheme.colors
    if (status == HostStatus.Connecting) {
        TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
        return
    }
    val fill = when (status) {
        HostStatus.Online -> colors.connection
        HostStatus.NeedsYou -> colors.warning
        else -> colors.mutedForeground.copy(alpha = 0.6f)
    }
    Box(Modifier.size(7.dp).background(fill, TroupeRadii.Full))
}

/** `.avatar`: the account's initials in a 32dp circle, or the User glyph. Opens Settings. */
@Composable
private fun AvatarButton(initials: String?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    if (initials.isNullOrBlank()) {
        TroupeIconButton(
            icon = TroupeIcons.User,
            contentDescription = "Settings",
            onClick = onClick,
            iconSize = 20.dp,
            tint = colors.secondaryForeground,
        )
        return
    }
    Box(
        Modifier
            .size(TroupeTouch.Floor)
            .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Settings" },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(32.dp)
                .background(colors.muted, TroupeRadii.Full)
                .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
            contentAlignment = Alignment.Center,
        ) {
            Text(text = initials.take(2), style = ShellText.chipOn, color = colors.foreground, maxLines = 1)
        }
    }
}

private fun ChatFilter.key(): String = when (this) {
    ChatFilter.All -> "all"
    ChatFilter.Quick -> "quick"
    is ChatFilter.Project -> "project:$id"
}

/** `.chips`: All, each project with its count, and Quick. The picked one wears the keycap. */
@Composable
private fun FilterChips(chips: List<FilterChip>, onEvent: (ShellEvent) -> Unit) {
    LazyRow(
        modifier = Modifier.fillMaxWidth(),
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(chips, key = { it.filter.key() }) { chip ->
            FilterChipItem(chip = chip, onEvent = onEvent)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun FilterChipItem(chip: FilterChip, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(17.dp)
    val interaction = remember { MutableInteractionSource() }
    val showProjects: (() -> Unit)? = if (chip.filter is ChatFilter.Project) {
        { onEvent(ShellEvent.OpenProjects) }
    } else {
        null
    }
    Box(
        Modifier
            .heightIn(min = TroupeTouch.Target)
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Tab,
                onLongClickLabel = if (showProjects != null) SHOW_PROJECTS else null,
                onLongClick = showProjects,
                onClick = { onEvent(ShellEvent.SetFilter(chip.filter)) },
            )
            .semantics {
                contentDescription = chip.a11yLabel
                this.selected = chip.selected
                if (showProjects != null) {
                    customActions = listOf(
                        CustomAccessibilityAction(SHOW_PROJECTS) {
                            showProjects()
                            true
                        },
                    )
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .heightIn(min = 34.dp)
                .then(if (chip.selected) Modifier.keycap(shape) else Modifier)
                .border(TroupeHairline.Thin, colors.popoverEdge, shape)
                .padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val ink = if (chip.selected) colors.foreground else colors.mutedForeground
            if (chip.filter == ChatFilter.Quick) {
                Icon(TroupeIcons.Zap, contentDescription = null, tint = ink, modifier = Modifier.size(15.dp))
            }
            Text(
                text = chip.label,
                style = if (chip.selected) ShellText.chipOn else ShellText.chip,
                color = ink,
                maxLines = 1,
            )
            chip.count?.let { Text(text = it.toString(), style = ShellText.chipCount, color = colors.mutedForeground, maxLines = 1) }
        }
    }
}

private const val SHOW_PROJECTS = "Show projects"

@Composable
private fun HomeList(home: HomeLists, onEvent: (ShellEvent) -> Unit) {
    val message = home.emptyMessage
    if (message != null) {
        CenteredNote(message)
        return
    }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        // The last row ends over the composer's fade.
        contentPadding = PaddingValues(bottom = 32.dp),
    ) {
        items(home.sections, key = { it.kind.name }) { section ->
            Column(Modifier.fillMaxWidth()) {
                ShellSectionLabel(section.kind.label)
                ChatRowCard(rows = section.rows, onEvent = onEvent)
            }
        }
    }
}

/** A muted line in the middle of the free space: an empty filter, an empty search. */
@Composable
internal fun CenteredNote(text: String, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize().padding(horizontal = 32.dp), contentAlignment = Alignment.Center) {
        Text(
            text = text,
            style = TroupeTheme.typography.body,
            color = TroupeTheme.colors.mutedForeground,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * `#b-first-day`: the mark, what happens when you start a chat, and three starters that open New
 * chat with the text filled in. The block sits at the bottom, by the composer, and scrolls when a
 * large font needs more room.
 */
@Composable
private fun FirstDay(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val computer = state.host?.name ?: "Your computer"
    val project = state.composerTarget.projectName
    val starters = if (project != null) {
        listOf(
            Starter(TroupeIcons.FolderGit2, "Explain how $project is laid out"),
            Starter(TroupeIcons.Bug, "Find a failing test and fix it"),
            Starter(TroupeIcons.FileText, "Add setup steps to the README"),
        )
    } else {
        listOf(
            Starter(TroupeIcons.Terminal, "Explain what a shell command does"),
            Starter(TroupeIcons.Regex, "Write a regex that matches an email address"),
            Starter(TroupeIcons.GitCommit, "Write a commit message for my changes"),
        )
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val minHeight = maxHeight
        Column(
            Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .heightIn(min = minHeight)
                .padding(bottom = 8.dp),
            verticalArrangement = Arrangement.Bottom,
        ) {
            Column(
                Modifier.padding(start = 24.dp, end = 24.dp, top = 28.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                FirstDayMark(size = 48.dp)
                Text(
                    text = "Your first chat",
                    style = ShellText.welcome,
                    color = colors.foreground,
                    modifier = Modifier.semantics { heading() },
                )
                Text(
                    text = "$computer is connected. Describe a task and an agent works on it there. " +
                        "You can lock your phone; we tell you when it needs you.",
                    style = ShellText.body,
                    color = colors.secondaryForeground,
                )
            }
            ShellSectionLabel(
                text = "Try one in ${project ?: "a quick chat"}",
                modifier = Modifier.padding(top = 8.dp),
            )
            Column(
                Modifier
                    .padding(horizontal = 12.dp)
                    .fillMaxWidth()
                    .shellCard()
                    .clip(ShellCardShape),
            ) {
                starters.forEachIndexed { index, starter ->
                    if (index > 0) ShellHairline(start = 46.dp)
                    StarterRow(starter = starter, onClick = { onEvent(ShellEvent.StartFromStarter(starter.text)) })
                }
            }
        }
    }
}

private data class Starter(val icon: ImageVector, val text: String)

/** `.b-start`: a prompt that fills New chat; nothing is sent. */
@Composable
private fun StarterRow(starter: Starter, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .clickable(interactionSource = interaction, indication = null, role = Role.Button, onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(starter.icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
        Text(text = starter.text, style = ShellText.starter, color = colors.foreground, modifier = Modifier.weight(1f))
        Icon(
            TroupeIcons.ArrowUp,
            contentDescription = null,
            tint = colors.mutedForeground,
            modifier = Modifier.size(18.dp).rotate(-45f),
        )
    }
}

/** The Troupe mark (`components/TermulMark.tsx`). */
@Composable
private fun FirstDayMark(size: Dp) {
    Icon(TroupeMarkVector, contentDescription = "Troupe", tint = TroupeTheme.colors.foreground, modifier = Modifier.size(size))
}

private const val MARK_PATH_A =
    "M272.622,302.62L251.873,302.62C254.474,302.62 256.699,300.753 257.148,298.192L288.639,157.389L248.668,157.389" +
        "L216.975,296.321C216.918,296.642 216.89,296.96 216.89,297.273C216.89,296.96 216.918,296.642 216.975,296.321" +
        "L248.668,157.389L354.887,157.389C358.216,157.389 360.739,160.394 360.163,163.673L353.504,201.53" +
        "C353.053,204.091 350.829,205.959 348.228,205.959L300.845,205.959L277.898,298.192" +
        "C277.448,300.753 275.223,302.62 272.622,302.62Z"

private const val MARK_PATH_B =
    "M146.496,133.765L139.837,171.622C139.261,174.901 141.784,177.907 145.113,177.907L190.062,177.907" +
        "L167.442,268.284C166.865,271.563 169.388,274.568 172.717,274.568L223.11,274.568" +
        "C225.71,274.568 227.935,272.701 228.385,270.14L258.769,135.621C259.346,132.342 256.824,129.337 253.494,129.337" +
        "L151.772,129.337C149.171,129.337 146.947,131.204 146.496,133.765Z"

private val TroupeMarkVector: ImageVector by lazy {
    ImageVector.Builder(name = "TroupeMark", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 569f, viewportHeight = 569f)
        .apply {
            // Centre the 507-tall artwork in a square viewport.
            group(translationY = 31f) {
                group(translationX = -446.039965f, translationY = -826.589138f) {
                    group(scaleX = 2.924821f, scaleY = 2.924821f, translationX = 37.282287f, translationY = 448.301549f) {
                        group(translationX = -26.278515f) {
                            addPath(
                                pathData = PathParser().parsePathString(MARK_PATH_A).toNodes(),
                                pathFillType = PathFillType.EvenOdd,
                                fill = SolidColor(Color.Black),
                            )
                        }
                        addPath(
                            pathData = PathParser().parsePathString(MARK_PATH_B).toNodes(),
                            pathFillType = PathFillType.EvenOdd,
                            fill = SolidColor(Color.Black),
                        )
                    }
                }
            }
        }
        .build()
}
