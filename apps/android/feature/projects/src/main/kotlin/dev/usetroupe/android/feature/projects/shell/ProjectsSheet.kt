package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetGroup
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

private const val ACTIONS_VIEW = "actions"
private const val NOTE_VIEW = "note"

/**
 * `#b-projects`: every project with its chat, working and needs-you counts, the quick chats and
 * Add project. A tap filters Home; a long press opens the project's actions view. Add project is
 * a note until the host can browse folders.
 */
@Composable
fun ProjectsSheet(sheet: ShellSheet.Projects, state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val actionsFor = sheet.actionsFor?.let { id -> state.projects.firstOrNull { it.id == id } }
    val path = when {
        sheet.actionsFor != null -> listOf(ACTIONS_VIEW)
        sheet.addNote -> listOf(NOTE_VIEW)
        else -> emptyList()
    }
    val title = when {
        sheet.actionsFor != null -> actionsFor?.name ?: "Project"
        sheet.addNote -> "Add project"
        else -> "Projects"
    }
    val computer = state.host?.name ?: "your computer"
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = title,
        path = path,
        onBack = { onEvent(ShellEvent.ProjectsBack) },
        bodySpacing = 10.dp,
    ) { route ->
        when (route) {
            ACTIONS_VIEW -> ProjectActions(project = actionsFor, onEvent = onEvent)
            NOTE_VIEW -> SheetNote("Add projects from Troupe on $computer.")
            else -> ProjectList(state = state, computer = computer, onEvent = onEvent)
        }
    }
}

@Composable
private fun ProjectList(state: ShellUiState, computer: String, onEvent: (ShellEvent) -> Unit) {
    val quickCount = state.chats.count { it.quick && !it.archived }
    SheetNote("on $computer")
    SheetGroup {
        state.projects.filter { !it.archived }.forEach { project ->
            ProjectRow(
                project = project,
                selected = state.filter == ChatFilter.Project(project.id),
                onClick = { onEvent(ShellEvent.SetFilter(ChatFilter.Project(project.id))) },
                onLongClick = { onEvent(ShellEvent.OpenProjectActions(project.id)) },
            )
        }
        QuickChatsRow(
            count = quickCount,
            selected = state.filter == ChatFilter.Quick,
            onClick = { onEvent(ShellEvent.SetFilter(ChatFilter.Quick)) },
        )
    }
    SheetGroup {
        SheetRow(
            title = "Add project",
            icon = TroupeIcons.FolderPlus,
            onClick = { onEvent(ShellEvent.OpenAddProjectNote) },
        )
        SheetRow(
            title = "Switch computer",
            icon = TroupeIcons.Monitor,
            chevron = true,
            onClick = { onEvent(ShellEvent.OpenComputers) },
        )
    }
}

private fun chats(count: Int): String = if (count == 1) "1 chat" else "$count chats"

private fun needYou(count: Int): String = if (count == 1) "1 needs you" else "$count need you"

/** `<name>, 3 chats, 1 working, 1 needs you`, without the parts that are zero. */
internal fun projectRowLabel(project: ProjectEntry): String = buildList {
    add(project.name)
    if (project.chatCount > 0) add(chats(project.chatCount))
    if (project.workingCount > 0) add("${project.workingCount} working")
    if (project.needsYouCount > 0) add(needYou(project.needsYouCount))
}.joinToString(", ")

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ProjectRow(project: ProjectEntry, selected: Boolean, onClick: () -> Unit, onLongClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val label = projectRowLabel(project)
    PickRow(
        modifier = Modifier
            .background(selectableRowFill(selected, interaction))
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onLongClickLabel = "Project actions",
                onLongClick = onLongClick,
                onClick = onClick,
            )
            .semantics {
                contentDescription = label
                this.selected = selected
            },
        lead = { LetterTile(project.letter) },
        title = project.name,
        meta = {
            Text(text = chats(project.chatCount), style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            if (project.workingCount > 0) {
                MetaDot()
                TroupeSpinner(size = 13.dp, tint = colors.mutedForeground)
                Text(text = "${project.workingCount} working", style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            }
        },
        trailing = if (project.needsYouCount > 0) {
            { NeedsYouPill(needYou(project.needsYouCount)) }
        } else {
            null
        },
    )
}

@Composable
private fun QuickChatsRow(count: Int, selected: Boolean, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val label = "Quick chats, no project, ${chats(count)}"
    PickRow(
        modifier = Modifier
            .background(selectableRowFill(selected, interaction))
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics {
                contentDescription = label
                this.selected = selected
            },
        lead = {
            Tile {
                Icon(TroupeIcons.Zap, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(16.dp))
            }
        },
        title = SearchModel.QUICK_CHATS,
        meta = {
            Text(text = HomeChat.NO_PROJECT, style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            MetaDot()
            Text(text = chats(count), style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
        },
        trailing = null,
    )
}

/**
 * A 60dp row of a pick-one sheet list (`.b-grp .row`): a 32dp tile, a title over a meta line,
 * and an optional trailing word. The caller's [modifier] carries the fill, the taps and the label.
 */
@Composable
internal fun PickRow(
    modifier: Modifier,
    lead: @Composable () -> Unit,
    title: String,
    meta: @Composable () -> Unit,
    trailing: (@Composable () -> Unit)?,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 60.dp)
            .padding(start = 14.dp, end = 12.dp, top = 8.dp, bottom = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        lead()
        Column(Modifier.weight(1f)) {
            Text(
                text = title,
                style = TroupeTheme.typography.sheetRowTitle,
                color = TroupeTheme.colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                Modifier.padding(top = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                meta()
            }
        }
        trailing?.invoke()
    }
}

/** `.b-pav`: a neutral 32dp tile; project tints stay out of pick lists. */
@Composable
internal fun Tile(content: @Composable () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(9.dp)
    Box(
        Modifier
            .size(32.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape),
        contentAlignment = Alignment.Center,
    ) {
        content()
    }
}

@Composable
private fun LetterTile(letter: String) {
    Tile { Text(text = letter, style = ShellText.chipOn, color = TroupeTheme.colors.secondaryForeground, maxLines = 1) }
}

/** The long-press view: the host default action, or why there is none. */
@Composable
private fun ProjectActions(project: ProjectEntry?, onEvent: (ShellEvent) -> Unit) {
    when {
        project == null -> SheetNote("This project is no longer on the computer.")
        project.isDefault -> SheetNote("${project.name} is the host default")
        !project.hasPath -> SheetNote("${project.name} has no folder, so it cannot be the host default.")
        else -> SheetGroup {
            SheetRow(
                title = "Set \"${project.name}\" as host default",
                icon = TroupeIcons.Home,
                onClick = { onEvent(ShellEvent.SetProjectDefault(project.id)) },
            )
        }
    }
}

/** A muted line of sheet copy. */
@Composable
internal fun SheetNote(text: String) {
    Text(
        text = text,
        style = TroupeTheme.typography.body,
        color = TroupeTheme.colors.mutedForeground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
    )
}
