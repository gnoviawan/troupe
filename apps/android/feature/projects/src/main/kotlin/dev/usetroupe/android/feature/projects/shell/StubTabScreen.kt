package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch

/**
 * Terminal, Files and GitHub until their units land: the project chip, the tab's title and an
 * honest empty state that names what the tab will show. No controls that do nothing.
 */
@Composable
fun StubTabScreen(
    tab: Tab,
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    tabBar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val project = state.project?.name ?: "your project"
    val computer = state.host?.name ?: "your computer"
    Column(
        modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ProjectChip(project = state.project, onClick = { onEvent(ShellEvent.OpenProjects) })
        }
        ShellLargeTitle(tab.label)
        Box(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 32.dp),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(
                    Modifier
                        .padding(bottom = 8.dp)
                        .size(56.dp)
                        .shellCard(RoundedCornerShape(16.dp), colors.secondary),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(tab.icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(26.dp))
                }
                Text(
                    text = "${tab.label} is coming to the phone app",
                    style = ShellText.barTitle,
                    color = colors.foreground,
                    textAlign = TextAlign.Center,
                )
                Text(
                    text = "It will show $project on $computer.",
                    style = TroupeTheme.typography.body,
                    color = colors.mutedForeground,
                    textAlign = TextAlign.Center,
                )
            }
        }
        tabBar()
    }
}

/** `.pchip`: the active project's letter and name. Opens the projects sheet. */
@Composable
internal fun ProjectChip(project: ProjectEntry?, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(18.dp)
    val tile = RoundedCornerShape(7.dp)
    val label = project?.let { "Project ${it.name}, switch project" } ?: "No project, switch project"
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
                .widthIn(max = 240.dp)
                .shellCard(shape, colors.secondary)
                .padding(start = 6.dp, end = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .size(24.dp)
                    .background(colors.muted, tile)
                    .border(TroupeHairline.Thin, colors.popoverEdge, tile),
                contentAlignment = Alignment.Center,
            ) {
                if (project != null) {
                    Text(text = project.letter, style = ShellText.pill, color = colors.secondaryForeground, maxLines = 1)
                } else {
                    Icon(TroupeIcons.FolderGit2, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
                }
            }
            Text(
                text = project?.name ?: "No project",
                style = ShellText.rowTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        }
    }
}
