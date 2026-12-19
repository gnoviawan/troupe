package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineTop
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The project switcher (`ProjectSwitcherDrawer`, `components/chat/ProjectSwitcherDrawer.tsx:204-240`,
 * phone bottom sheet): each row is an 18dp colour avatar, the name, an optional `Default` tag and a
 * `Current` label; the current row is the neutral keycap and carries the settings gear; a non-default
 * project with a path offers Set as host default. `Add project` is pinned at the foot.
 */
@Composable
fun ProjectSwitcherSheet(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = "Projects",
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
    ) {
        Column(Modifier.fillMaxWidth().padding(8.dp)) {
            if (state.projects.isEmpty()) {
                Text(
                    text = "No projects available. Add one to get started.",
                    style = TroupeTheme.typography.body,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 16.dp),
                )
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    state.projects.forEach { project ->
                        ProjectRow(project = project, onEvent = onEvent)
                    }
                }
            }
        }
        Box(
            Modifier
                .fillMaxWidth()
                .hairlineTop(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular)
                .padding(8.dp),
        ) {
            ShellActionRow(
                label = "Add project",
                icon = TroupeIcons.Plus,
                onClick = { onEvent(ShellEvent.AddProject) },
            )
        }
    }
}

@Composable
private fun ProjectRow(project: ProjectEntry, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val canSwitch = !project.isCurrent && !project.archived
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .heightIn(min = 44.dp)
                .then(if (project.isCurrent) Modifier.keycap(TroupeRadii.MdShape) else Modifier)
                .background(
                    if (project.isCurrent) Color.Transparent else pressedRowFill(interaction),
                    TroupeRadii.MdShape,
                )
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    enabled = canSwitch,
                    role = Role.Button,
                    onClick = { onEvent(ShellEvent.SelectProject(project.id)) },
                )
                .padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ProjectAvatar(project, size = 18.dp)
            Text(
                text = project.name,
                style = TroupeTheme.typography.body,
                color = if (project.archived) colors.disabledForeground else colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (project.isDefault) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        TroupeIcons.Home,
                        contentDescription = null,
                        tint = colors.mutedForeground,
                        modifier = Modifier.size(14.dp),
                    )
                    Text(
                        text = "Default",
                        style = TroupeTheme.typography.caption,
                        color = colors.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
            if (project.isCurrent) {
                Text(
                    text = "Current",
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    maxLines = 1,
                )
            }
        }
        if (project.isCurrent) {
            TroupeIconButton(
                icon = TroupeIcons.Settings,
                contentDescription = "\"${project.name}\" project settings",
                onClick = { onEvent(ShellEvent.OpenProjectSettings) },
                iconSize = 18.dp,
                tint = colors.mutedForeground,
                modifier = Modifier.padding(start = 4.dp),
            )
        }
        if (!project.isDefault && !project.archived && project.hasPath) {
            TroupeIconButton(
                icon = TroupeIcons.Home,
                contentDescription = "Set \"${project.name}\" as host default",
                onClick = { onEvent(ShellEvent.SetProjectDefault(project.id)) },
                iconSize = 18.dp,
                tint = colors.mutedForeground,
                modifier = Modifier.padding(start = 4.dp),
            )
        }
    }
}
