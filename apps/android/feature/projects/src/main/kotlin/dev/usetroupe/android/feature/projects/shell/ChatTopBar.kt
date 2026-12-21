package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/** A word plus a dot that replaces the place in the chat's second line (mockups `approval`, `c-chat-error`). */
enum class ChatStatusWord(val label: String) {
    /** A permission or question waits: warning means it needs you. */
    WaitingForYou("Waiting for you"),

    /** The chat could not be restored: destructive means it failed. */
    CouldntOpen("Couldn't open"),
}

/**
 * The chat's app bar (`#chat-working .ab`): back, the title over its `agent · project` line, and
 * the ⋮ that opens the chat's actions. A [status] turns the line into `agent · • status`. The
 * caller applies the status bar inset.
 */
@Composable
fun ChatTopBar(
    state: ShellUiState,
    onBack: () -> Unit,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
    status: ChatStatusWord? = null,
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
            if (status == null) {
                Text(
                    text = state.subtitle,
                    style = ShellText.meta,
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            } else {
                val tone = if (status == ChatStatusWord.WaitingForYou) colors.warning else colors.destructive
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    state.agentName?.let {
                        Text("$it \u00B7", style = ShellText.meta, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    Box(Modifier.size(6.dp).background(tone, CircleShape))
                    Text(status.label, style = ShellText.meta, fontWeight = FontWeight.Medium, color = tone, maxLines = 1)
                }
            }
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
