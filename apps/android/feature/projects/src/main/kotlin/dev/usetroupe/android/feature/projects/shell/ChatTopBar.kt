package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTypography
import dev.usetroupe.android.core.design.fadeEnd

/**
 * The one status after the chat's place (mockup `header()`). Working is a muted spinner and the
 * word, Needs you the warning pill; the rest are plain words in their role (`status.md`). An idle
 * chat shows none.
 */
enum class ChatHeaderStatus(val label: String) {
    Working("Working"),
    NeedsYou("Needs you"),
    Stopped("Stopped"),

    /** The last turn failed, or the chat could not be restored. */
    Failed("Failed"),

    /** The link to the computer dropped and retries on its own. */
    Reconnecting("Reconnecting"),

    /** The computer has been out of reach for a while. */
    Offline("Offline"),
}

/** The top bar's place text: the project, then the branch when there is one. */
fun chatPlace(project: String, branch: String?): String =
    listOfNotNull(project, branch?.takeIf { it.isNotBlank() }).joinToString(" \u00B7 ")

/**
 * The chat's app bar (`.ab`): back, the title over its second line, and the ⋮ that opens the
 * chat's actions. The second line is the agent's logo, then `project · branch`, then [status].
 * The caller applies the status bar inset.
 */
@Composable
fun ChatTopBar(
    state: ShellUiState,
    onBack: () -> Unit,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
    status: ChatHeaderStatus? = null,
    branch: String? = null,
) {
    ChatHeaderBar(
        title = state.title,
        place = chatPlace(state.place, branch),
        agentName = state.agentName,
        agentLogo = state.agentLogo,
        status = status,
        onBack = onBack,
        modifier = modifier,
    ) {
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

/**
 * A chat header without the shell's state, for any chat-like screen (a subagent's too): the
 * title over `logo · place · status`. Long text fades at the end, never an ellipsis
 * (composer-v2 "Long text"). TalkBack reads the agent's name on the logo.
 */
@Composable
fun ChatHeaderBar(
    title: String,
    place: String,
    agentName: String?,
    agentLogo: AgentLogoSpec?,
    status: ChatHeaderStatus?,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    trailing: (@Composable () -> Unit)? = null,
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
        Column(Modifier.weight(1f).padding(start = 4.dp, end = if (trailing == null) 12.dp else 4.dp)) {
            FadingLine(
                text = title,
                style = HeaderText.title,
                color = colors.foreground,
                modifier = Modifier.fillMaxWidth().semantics { heading() },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(16.dp).semantics { agentName?.let { contentDescription = it } }, contentAlignment = Alignment.Center) {
                    AgentGlyph(logo = agentLogo, name = agentName, size = 16.dp)
                }
                FadingLine(
                    text = place,
                    style = HeaderText.subtitle,
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f, fill = false),
                )
                status?.let { HeaderStatus(it) }
            }
        }
        trailing?.invoke()
    }
}

@Composable
private fun HeaderStatus(status: ChatHeaderStatus) {
    val colors = TroupeTheme.colors
    if (status == ChatHeaderStatus.NeedsYou) {
        NeedsYouPill(status.label)
        return
    }
    Text("\u00B7", style = HeaderText.subtitle, color = colors.mutedForeground)
    if (status == ChatHeaderStatus.Working) TroupeSpinner(size = 12.dp, tint = colors.mutedForeground)
    val ink = when (status) {
        ChatHeaderStatus.Failed -> colors.destructive
        ChatHeaderStatus.Reconnecting -> colors.connection
        else -> colors.mutedForeground
    }
    val away = status == ChatHeaderStatus.Reconnecting || status == ChatHeaderStatus.Offline
    Text(
        text = status.label,
        style = HeaderText.subtitle,
        color = ink,
        maxLines = 1,
        softWrap = false,
        modifier = if (away) Modifier.semantics { liveRegion = LiveRegionMode.Polite } else Modifier,
    )
}

/**
 * One line that fades over its last 24dp only once it overflows, so a short place keeps its last
 * letters while its box hugs the text.
 */
@Composable
private fun FadingLine(text: String, style: TextStyle, color: Color, modifier: Modifier = Modifier) {
    var clipped by remember(text) { mutableStateOf(false) }
    Text(
        text = text,
        style = style,
        color = color,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
        onTextLayout = { clipped = it.hasVisualOverflow },
        modifier = modifier.then(if (clipped) Modifier.fadeEnd() else Modifier),
    )
}

/** composer-v2 "Phone header": title 15/20 medium, subtitle 14/18. */
private object HeaderText {
    private val base = TroupeTypography.Default
    val title: TextStyle = base.row.copy(fontSize = 15.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
    val subtitle: TextStyle = base.row.copy(fontSize = 14.sp, lineHeight = 18.sp)
}
