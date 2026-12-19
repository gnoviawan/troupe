package dev.usetroupe.android.feature.projects.shell

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * Small shell-only pieces. They are built here because :core:design has no equivalent yet; the
 * unit's report proposes moving the project avatar, host lamp and tag into :core:design.
 */

/**
 * `h3.label-group` (`index.css:1121-1124`): `text-xs` medium on a 1.4 line, muted by the caller.
 * The phone text floor (`index.css:926-932`) makes `text-xs` 15px on a touch phone, so 15/21.
 */
@Composable
fun groupLabelStyle(): TextStyle = TroupeTheme.typography.caption.copy(
    fontSize = 15.sp,
    lineHeight = 21.sp,
    fontWeight = FontWeight.Medium,
)

/** The project tint tokens (`index.css:373-381`). */
@Composable
fun ProjectColor.toColor(): Color {
    val colors = TroupeTheme.colors
    return when (this) {
        ProjectColor.Blue -> colors.projectBlue
        ProjectColor.Purple -> colors.projectPurple
        ProjectColor.Green -> colors.projectGreen
        ProjectColor.Yellow -> colors.projectYellow
        ProjectColor.Red -> colors.projectRed
        ProjectColor.Cyan -> colors.projectCyan
        ProjectColor.Pink -> colors.projectPink
        ProjectColor.Orange -> colors.projectOrange
        ProjectColor.Gray -> colors.projectGray
    }
}

/**
 * `ProjectIcon` (`components/ProjectIcon.tsx:22-49`): a coloured square with the name's first
 * letter, 12sp semibold on white. No project draws `FolderGit2` instead.
 */
@Composable
fun ProjectAvatar(project: ProjectEntry?, size: Dp = 20.dp) {
    val colors = TroupeTheme.colors
    if (project == null) {
        Box(Modifier.size(size), contentAlignment = Alignment.Center) {
            Icon(
                TroupeIcons.FolderGit2,
                contentDescription = null,
                tint = colors.mutedForeground,
                modifier = Modifier.size(16.dp),
            )
        }
        return
    }
    Box(
        Modifier
            .size(size)
            .background(project.color.toColor(), RoundedCornerShape(TroupeRadii.Sm)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = project.letter,
            color = colors.primaryForeground,
            fontSize = 12.sp,
            lineHeight = 12.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

/**
 * The 44dp action row every shell sheet shares (`mobile/mobile-sheet-rows.ts:16-28`): 6dp radius,
 * 12dp side padding, an 8dp gap and a 16dp icon. Pressed rows take `foreground` at 10% (a touch has
 * no hover), destructive rows a red tint.
 */
@Composable
fun ShellActionRow(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    destructive: Boolean = false,
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val fill by animateColorAsState(
        when {
            pressed && destructive -> colors.destructive.copy(alpha = 0.10f)
            pressed -> colors.foreground.copy(alpha = 0.10f)
            else -> Color.Transparent
        },
        tween(TroupeDurations.QUICK),
        label = "action-row-fill",
    )
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .background(fill, TroupeRadii.MdShape)
            .clickable(
                interactionSource = interaction,
                indication = null,
                enabled = enabled,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) {
            Icon(
                icon,
                contentDescription = null,
                tint = if (destructive) colors.destructive else colors.mutedForeground,
                modifier = Modifier.size(16.dp),
            )
        }
        Text(
            text = label,
            style = TroupeTheme.typography.body,
            color = when {
                destructive -> colors.destructive
                enabled -> colors.foreground
                else -> colors.disabledForeground
            },
            maxLines = 1,
        )
    }
}

/** The divider above a destructive row: `mt-1 border-t border-border/60 pt-1`. */
@Composable
fun ShellActionDivider() {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .fillMaxWidth()
            .padding(top = 4.dp)
            .height(TroupeHairline.Thin)
            .background(colors.border.copy(alpha = 0.6f)),
    )
}

/**
 * The picker's status line (`shared/remote-access/status.ts:55-69`): a 6dp lamp and one word.
 * Connecting swaps the lamp for a 12dp spinner.
 */
@Composable
fun HostStatusLine(status: HostStatus, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val word = when (status) {
        HostStatus.Online -> "Online"
        HostStatus.Connecting -> "Connecting"
        HostStatus.Offline -> "Offline"
        HostStatus.NeedsYou -> "Needs you"
    }
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (status == HostStatus.Connecting) {
            TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
        } else {
            val dot = when (status) {
                HostStatus.Online -> colors.connection
                HostStatus.NeedsYou -> colors.warning
                else -> colors.mutedForeground.copy(alpha = 0.5f)
            }
            Box(Modifier.size(6.dp).background(dot, TroupeRadii.Full))
        }
        Text(
            text = word,
            style = TroupeTheme.typography.caption,
            color = if (status == HostStatus.NeedsYou) colors.warning else colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/** `Tag` (`components/settings/remote-access/parts.tsx:29-35`): a small neutral chip. */
@Composable
fun ShellTag(text: String) {
    val colors = TroupeTheme.colors
    Text(
        text = text,
        style = TroupeTheme.typography.caption,
        color = colors.foreground,
        maxLines = 1,
        modifier = Modifier
            .background(colors.foreground.copy(alpha = 0.08f), RoundedCornerShape(TroupeRadii.Md))
            .padding(horizontal = 6.dp, vertical = 2.dp),
    )
}

/** The pressed fill of a plain row (the drawer project and host rows are ghost buttons). */
@Composable
fun pressedRowFill(interactionSource: InteractionSource): Color {
    val pressed by interactionSource.collectIsPressedAsState()
    return animateColorAsState(
        if (pressed) TroupeTheme.colors.secondary else Color.Transparent,
        tween(TroupeDurations.PRESS),
        label = "row-fill",
    ).value
}
