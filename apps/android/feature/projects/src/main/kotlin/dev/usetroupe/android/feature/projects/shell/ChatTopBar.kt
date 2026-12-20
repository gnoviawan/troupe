package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The chat's app bar (`#chat-working .ab`): back, the title over its `agent · project` line, and
 * the ⋮ that opens the chat's actions. The caller applies the status bar inset.
 */
@Composable
fun ChatTopBar(
    state: ShellUiState,
    onBack: () -> Unit,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(icon = TroupeIcons.ArrowLeft, contentDescription = "Back", onClick = onBack, iconSize = 20.dp)
        Column(Modifier.weight(1f).padding(horizontal = 4.dp)) {
            Text(
                text = state.title,
                style = ShellText.barTitle,
                color = colors.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                text = state.subtitle,
                style = ShellText.meta,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        // The vertical ellipsis: the horizontal glyph turned a quarter (the round button is symmetric).
        TroupeIconButton(
            icon = TroupeIcons.MoreHorizontal,
            contentDescription = "More options",
            onClick = { onEvent(ShellEvent.OpenChatMenu) },
            iconSize = 20.dp,
            modifier = Modifier.rotate(90f),
        )
    }
}
