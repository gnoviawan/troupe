package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.RowTile
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.Segment
import dev.usetroupe.android.core.design.SegmentOption
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.lineHeightOf
import dev.usetroupe.android.core.design.pressFill
import dev.usetroupe.android.core.design.segmentHeight
import dev.usetroupe.android.core.design.sheet.SheetHeight
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.twoLineRowHeight
import kotlin.math.max

private const val ACTIONS_VIEW = "actions"
private const val RENAME_VIEW = "rename"

private val ViewTop = 14.dp

/**
 * What every tab's header opens: the computer, the project, and on Chats how Home is laid out. A
 * pick closes it, but for the layout. Only Chats can show all chats or the quick ones; the other
 * tabs always have a project. A long press on a project opens its actions.
 *
 * The computers stand still over the projects. The sheet has the height the fullest computer needs, up
 * to that of every sheet that keeps still, so it is the same one for each of them.
 *
 * @param changes the uncommitted lines of each project, by its id; asked only while the list shows
 */
@Composable
fun ScopeSheet(
    sheet: ShellSheet.Scope,
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    changes: @Composable () -> Map<String, DiffStat>,
) {
    // Kept while it is open: what arrives in it then does not change its height. Null: nothing is known yet.
    val fullest = rememberSaveable { max(state.projects.count { !it.archived }, state.mostProjects).takeIf { it > 0 || state.loaded } }
    val onChats = sheet.tab == Tab.Chats
    val views = onChats && state.homeViews.size > 1
    val project = sheet.actionsFor?.let { id -> state.projects.firstOrNull { it.id == id } }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = when {
            sheet.renameDraft != null -> "Rename project"
            sheet.actionsFor != null -> project?.name ?: "Project"
            else -> "Show"
        },
        path = listOfNotNull(ACTIONS_VIEW.takeIf { sheet.actionsFor != null }, RENAME_VIEW.takeIf { sheet.renameDraft != null }),
        onBack = { onEvent(ShellEvent.ScopeBack) },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        tall = { route -> route == null },
        tallHeight = SheetHeight.Frame(needs = fullest?.let { heightFor(it, onChats, views) } ?: Dp.Infinity),
        pinned = { route -> if (route == null) Computers(state, onEvent) },
        actions = {
            if (sheet.actionsFor == null) {
                HeaderAction(TroupeIcons.Settings, "Manage computers", onClick = { onEvent(ShellEvent.OpenManageComputers) })
            }
        },
    ) { route ->
        when (route) {
            ACTIONS_VIEW -> ProjectActions(project, state.canWrite, onEvent)
            RENAME_VIEW -> RenameProject(sheet.renameDraft.orEmpty(), onEvent)
            else -> if (state.loaded) {
                Choices(onChats, state, changes(), onEvent)
                if (views) HomeViews(state, onEvent)
            } else {
                RowsToCome()
            }
        }
    }
}

/** What the sheet needs under its title for a computer with [projects] of them. */
@Composable
private fun heightFor(projects: Int, onChats: Boolean, views: Boolean): Dp {
    val computers = 2.dp + TroupeTouch.Floor + 8.dp
    // Without a project there is a note in their place.
    val rows = twoLineRowHeight() * (projects.coerceAtLeast(1) + if (onChats) 2 else 0)
    val view = if (views) ViewTop + lineHeightOf(TroupeTheme.typography.sectionLabel) + 3.dp + 3.dp + segmentHeight() + 4.dp else 0.dp
    // One more for what the pixels of the parts round up to: a list that just fits does not scroll.
    return computers + rows + view + 1.dp
}

/** The computers side by side, starting at the shown one, then "+" to add one. */
@Composable
private fun Computers(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val peek = with(LocalDensity.current) { 56.dp.roundToPx() }
    val list = rememberLazyListState(
        initialFirstVisibleItemIndex = state.hosts.indexOfFirst { it.isActive }.coerceAtLeast(0),
        initialFirstVisibleItemScrollOffset = if (state.hosts.firstOrNull()?.isActive == false) -peek else 0,
    )
    LazyRow(
        modifier = Modifier.fillMaxWidth().selectableGroup(),
        state = list,
        contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 2.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        items(state.hosts, key = { it.id }) { host ->
            ComputerChip(
                host = host,
                link = if (host.isActive) state.link.state else host.status.link,
                onClick = { onEvent(ShellEvent.SelectHost(host.id)) },
            )
        }
        item(key = "add") {
            Box(
                Modifier
                    .size(TroupeTouch.Floor)
                    .clip(TroupeRadii.ButtonShape)
                    .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = { onEvent(ShellEvent.AddHost) })
                    .pressFill()
                    .semantics { contentDescription = "Add a computer" },
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.Plus, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(18.dp))
            }
        }
    }
}

@Composable
private fun ComputerChip(host: HostEntry, link: ScopeLink, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val style = TroupeTheme.typography.control
    Row(
        Modifier
            .then(if (host.isActive) Modifier.keycap(TroupeRadii.ButtonShape, raised = true) else Modifier)
            .clip(TroupeRadii.ButtonShape)
            .selectable(selected = host.isActive, interactionSource = null, indication = null, role = Role.Tab, onClick = onClick)
            .pressFill()
            .semantics { contentDescription = computerLabel(host, link) }
            .heightIn(min = TroupeTouch.Floor)
            .padding(horizontal = 12.dp)
            .neverNarrower(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ScopeLamp(link)
        Text(
            text = host.name,
            style = style,
            color = if (host.isActive) colors.foreground else colors.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.widthIn(max = 160.dp),
        )
        link.word?.let { Text(it, style = style.copy(fontWeight = FontWeight.Normal), color = colors.mutedForeground, maxLines = 1) }
    }
}

/** Keeps the room of the words it had, so a computer that connects does not pull the ones after it along. */
@Composable
private fun Modifier.neverNarrower(): Modifier {
    val widest = remember { intArrayOf(0) }
    return layout { measurable, constraints ->
        val body = measurable.measure(constraints)
        widest[0] = maxOf(widest[0], body.width)
        layout(widest[0], body.height) { body.placeRelative(0, 0) }
    }
}

/** `Studio, Online, via relay`: what a screen reader says for a computer. */
private fun computerLabel(host: HostEntry, link: ScopeLink): String =
    if (link == ScopeLink.NotAllowed) "${host.name}, ${link.word}" else listOfNotNull(host.name, host.status.word, host.detail).joinToString(", ")

private val HostStatus.link: ScopeLink
    get() = when (this) {
        HostStatus.Online -> ScopeLink.Online
        HostStatus.Connecting -> ScopeLink.Connecting
        HostStatus.Offline -> ScopeLink.Offline
        HostStatus.NeedsYou -> ScopeLink.NeedsYou
    }

/** Beside the lamp, so its colour is not the only sign. Nothing while the computer is there. */
private val ScopeLink.word: String?
    get() = when (this) {
        ScopeLink.Online -> null
        ScopeLink.Connecting -> "connecting"
        ScopeLink.Reconnecting -> "reconnecting"
        ScopeLink.Offline -> "offline"
        ScopeLink.NotAllowed -> "remote access is off"
        ScopeLink.NeedsYou -> "needs you"
    }

/** Where the projects will be, while nothing is known of them. */
@Composable
private fun RowsToCome() = Column(Modifier.clearAndSetSemantics { contentDescription = "Loading projects" }) {
    val fill = TroupeTheme.colors.muted
    listOf(0.34f, 0.46f, 0.28f, 0.4f).forEach { width ->
        Row(
            Modifier.fillMaxWidth().height(TroupeLayout.SheetRow).padding(start = TroupeLayout.SheetInset, end = TroupeLayout.RowEnd),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RowTile {}
            Box(Modifier.fillMaxWidth(width).height(12.dp).background(fill, TroupeRadii.Full))
        }
    }
}

@Composable
private fun Choices(onChats: Boolean, state: ShellUiState, changes: Map<String, DiffStat>, onEvent: (ShellEvent) -> Unit) {
    val counts = remember(state.chats) { ScopeCounts.of(state.chats) }
    val projects = state.projects.filterNot { it.archived }
    if (onChats) {
        ChoiceRow(ShellTitles.ALL_CHATS, counts.all, state.filter == ChatFilter.All, icon = TroupeIcons.Layers) {
            onEvent(ShellEvent.SetFilter(ChatFilter.All))
        }
    }
    projects.forEach { project ->
        key(project.id) {
            val filter = ChatFilter.Project(project.id)
            SheetRow(
                title = project.name,
                subtitle = (counts.byProject[project.id] ?: ChatCounts()).words(),
                leading = { RowTile { Text(project.letter, style = TroupeTheme.typography.control, color = TroupeTheme.colors.secondaryForeground) } },
                value = changes[project.id]?.words(),
                selected = if (onChats) state.filter == filter else project.isCurrent,
                onLongClick = if (state.canWrite) ({ onEvent(ShellEvent.OpenProjectActions(project.id)) }) else null,
                onLongClickLabel = "Project actions",
                onClick = { onEvent(ShellEvent.SetFilter(filter)) },
            )
        }
    }
    if (projects.isEmpty()) RowNote("No projects yet. Add them in Troupe on ${state.host?.name ?: "your computer"}.")
    if (onChats) {
        ChoiceRow(ShellTitles.QUICK_CHATS, counts.quick, state.filter == ChatFilter.Quick, icon = TroupeIcons.Chat) {
            onEvent(ShellEvent.SetFilter(ChatFilter.Quick))
        }
    }
}

@Composable
private fun ChoiceRow(title: String, counts: ChatCounts, selected: Boolean, icon: ImageVector, onClick: () -> Unit) = SheetRow(
    title = title,
    subtitle = counts.words(),
    leading = { RowTile { Icon(icon, contentDescription = null, tint = TroupeTheme.colors.secondaryForeground, modifier = Modifier.size(17.dp)) } },
    selected = selected,
    onClick = onClick,
)

/** What the chats of one choice do. */
@Immutable
internal data class ChatCounts(val chats: Int = 0, val needYou: Int = 0, val working: Int = 0)

/** [ChatCounts] of every choice in the sheet; an archived chat is in none. */
@Immutable
internal data class ScopeCounts(val all: ChatCounts, val quick: ChatCounts, val byProject: Map<String, ChatCounts>) {
    companion object {
        fun of(chats: List<HomeChat>): ScopeCounts {
            val listed = chats.filterNot { it.archived }
            return ScopeCounts(
                all = count(listed),
                quick = count(listed.filter { it.quick }),
                byProject = listed.filter { !it.quick && !it.legacy && it.projectId != null }.groupBy { it.projectId!! }.mapValues { count(it.value) },
            )
        }

        private fun count(chats: List<HomeChat>) =
            ChatCounts(chats.size, chats.count { it.waits }, chats.count { it.status == RowStatus.Working })
    }
}

/** "3 need you, 2 working", else how many there are. */
@Composable
private fun ChatCounts.words(): AnnotatedString {
    val warning = SpanStyle(color = TroupeTheme.colors.warning)
    return buildAnnotatedString {
        if (needYou > 0) withStyle(warning) { append(if (needYou == 1) "1 needs you" else "$needYou need you") }
        if (needYou > 0 && working > 0) append(", ")
        if (working > 0) append("$working working")
        if (length == 0) {
            append(
                when (chats) {
                    0 -> "No chats yet"
                    1 -> "1 chat"
                    else -> "$chats chats"
                },
            )
        }
    }
}

@Composable
internal fun DiffStat.words(): AnnotatedString {
    val colors = TroupeTheme.colors
    return buildAnnotatedString {
        withStyle(SpanStyle(color = colors.diffAddedForeground, fontFeatureSettings = "tnum")) { append("+$added") }
        append(" ")
        withStyle(SpanStyle(color = colors.destructive, fontFeatureSettings = "tnum")) { append("\u2212$removed") }
    }
}

@Composable
private fun HomeViews(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    SectionLabel("View", top = ViewTop)
    Segment(
        options = state.homeViews.map { SegmentOption(it, it.label) },
        selected = state.homeView,
        onSelect = { onEvent(ShellEvent.SetHomeView(it)) },
        label = "View",
        modifier = Modifier.padding(start = TroupeLayout.SheetInset, end = TroupeLayout.SheetInset, top = 3.dp, bottom = 4.dp),
    )
}

/** The long press on a project. */
@Composable
private fun ProjectActions(project: ProjectEntry?, canWrite: Boolean, onEvent: (ShellEvent) -> Unit) {
    if (project == null || !canWrite) {
        RowNote(if (project == null) "This project is no longer on the computer." else "This phone can only view.")
        return
    }
    SheetRow(title = "Rename project", icon = TroupeIcons.Edit, onClick = { onEvent(ShellEvent.StartRenameProject) })
    SheetRow(
        title = "Set as default project",
        icon = TroupeIcons.Home,
        subtitle = "New devices start in this project",
        enabled = project.hasPath && !project.isDefault,
        reason = if (project.isDefault) "It is the default project" else "It has no folder on the computer",
        onClick = { onEvent(ShellEvent.SetProjectDefault(project.id)) },
    )
}

@Composable
private fun RenameProject(draft: String, onEvent: (ShellEvent) -> Unit) {
    Column(Modifier.padding(horizontal = TroupeLayout.SheetInset, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RenameField(
            value = draft,
            label = "Project name",
            onValueChange = { onEvent(ShellEvent.ChangeRenameDraft(it)) },
            onDone = { if (draft.isNotBlank()) onEvent(ShellEvent.CommitRenameProject) },
        )
        TroupeButton(
            text = "Save",
            onClick = { onEvent(ShellEvent.CommitRenameProject) },
            enabled = draft.isNotBlank(),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
