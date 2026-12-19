package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.ShellSheetBodyPadding
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The header ⋯ sheet (`MobileHeaderMoreSheet`, `components/mobile/MobileHeaderMoreSheet.tsx`).
 * v1 rows only: Project settings, Report a bug, and — with a chat on screen — Reload this chat and
 * the destructive Close chat. Git changes, Files, Command palette and New terminal are out of v1.
 */
@Composable
fun HeaderMoreSheet(state: ShellUiState, onEvent: (ShellEvent) -> Unit) {
    val colors = TroupeTheme.colors
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(ShellEvent.CloseSheet) },
        title = state.title,
        bodyPadding = ShellSheetBodyPadding,
        bodySpacing = 0.dp,
    ) {
        Text(
            text = state.subtitle,
            style = TroupeTheme.typography.caption,
            color = colors.mutedForeground,
            textAlign = TextAlign.Center,
            maxLines = 1,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp)
                .padding(bottom = 8.dp),
        )
        ShellActionRow(
            label = "Project settings",
            icon = TroupeIcons.Settings,
            enabled = state.project != null,
            onClick = { onEvent(ShellEvent.OpenProjectSettings) },
        )
        ShellActionRow(
            label = "Report a bug",
            icon = TroupeIcons.Bug,
            onClick = { onEvent(ShellEvent.ReportBug) },
        )
        if (state.chatOnScreen) {
            ShellActionRow(
                label = "Reload this chat",
                icon = TroupeIcons.RefreshCw,
                onClick = { onEvent(ShellEvent.ReloadChat) },
            )
            ShellActionDivider()
            ShellActionRow(
                label = "Close chat",
                icon = TroupeIcons.X,
                destructive = true,
                onClick = { onEvent(ShellEvent.CloseChat) },
            )
        }
    }
}
