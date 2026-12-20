package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.fadeEnd
import dev.usetroupe.android.core.design.hairlineBottom

/**
 * `MobileShellHeader` (`components/mobile/MobileShellHeader.tsx:81-230`): 56dp, 4dp gap, a 60%
 * bottom hairline; ☰, the title block (title + subtitle with a 12dp chevron), the attention pill,
 * ✎ new chat and ⋯ more (with a chat on screen), each a 44dp square. Icons draw at 16dp because the web `Button` clamps
 * every svg to `size-4` (`ui/button.tsx:33`).
 */
@Composable
fun MobileShellHeader(
    state: ShellUiState,
    onEvent: (ShellEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val hasAttention = state.attentionCount > 0
    Row(
        modifier
            .testTag("shell-header")
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .padding(horizontal = 8.dp)
            .hairlineBottom(colors.border.copy(alpha = 0.6f), TroupeHairline.Regular),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        TroupeIconButton(
            icon = TroupeIcons.Menu,
            contentDescription = if (hasAttention) {
                "Open menu, ${chatsNeedYou(state.attentionCount)}"
            } else {
                "Open menu"
            },
            onClick = { onEvent(ShellEvent.OpenDrawer) },
            modifier = Modifier.testTag("menu-button"),
            iconSize = 16.dp,
        )

        // The title block is the project switcher: the subtitle's ::after covers the whole block
        // on the web, so tapping the title opens Projects too.
        val interaction = remember { MutableInteractionSource() }
        Column(
            Modifier
                .weight(1f)
                .heightIn(min = 56.dp)
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClickLabel = "Switch project",
                    onClick = { onEvent(ShellEvent.OpenProjectSwitcher) },
                )
                .semantics { contentDescription = state.subtitleLabel }
                .padding(start = 4.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(
                text = state.title,
                style = type.sheetRowTitle.copy(fontWeight = FontWeight.Medium),
                color = colors.foreground,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Clip,
                modifier = Modifier
                    .fillMaxWidth()
                    .fadeEnd()
                    .semantics { heading() },
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SubtitleText(text = state.subtitle)
                Icon(
                    TroupeIcons.ChevronDown,
                    contentDescription = null,
                    tint = colors.mutedForeground,
                    modifier = Modifier.size(12.dp),
                )
            }
        }

        if (hasAttention) {
            AttentionPill(count = state.attentionCount, onClick = { onEvent(ShellEvent.OpenDrawer) })
        }

        TroupeIconButton(
            icon = TroupeIcons.MessageSquarePlus,
            contentDescription = "New chat",
            onClick = { onEvent(ShellEvent.NewChat) },
            modifier = Modifier.testTag("new-chat-button"),
            iconSize = 16.dp,
            enabled = state.canNewChat,
        )
        // Every ⋯ row acts on the chat on screen, so with none there is no ⋯.
        if (state.chatOnScreen) {
            TroupeIconButton(
                icon = TroupeIcons.MoreHorizontal,
                contentDescription = "More",
                onClick = { onEvent(ShellEvent.OpenMoreSheet) },
                iconSize = 16.dp,
            )
        }
    }
}

/**
 * The attention pill: 28dp tall, `warning` at 20%, an 8dp dot and the count (capped at `9+`),
 * tabular figures. Its 44dp hit area comes from the 28dp pill inside a 44dp box.
 */
@Composable
private fun AttentionPill(count: Int, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val label = if (count == 1) "1 other chat needs you" else "$count other chats need you"
    Box(
        Modifier
            .width(44.dp)
            .heightIn(min = 44.dp)
            .clickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Row(
            Modifier
                .heightIn(min = 28.dp)
                .background(colors.warning.copy(alpha = 0.2f), TroupeRadii.Full)
                .padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.size(8.dp).background(colors.warning, TroupeRadii.Full))
            Text(
                text = if (count > 9) "9+" else count.toString(),
                style = TroupeTheme.typography.numeric.copy(fontWeight = FontWeight.SemiBold),
                color = colors.warning,
                maxLines = 1,
            )
        }
    }
}

/** `chatsNeedYou` (`MobileShellHeader.tsx:39-41`). */
internal fun chatsNeedYou(count: Int): String =
    if (count == 1) "1 chat needs you" else "$count chats need you"

/**
 * The header subtitle. The web fades it only while it is cut off (`useOverflowFade`), so a short
 * subtitle renders plainly next to its chevron. :core:design's `fadeEnd` always fades the last
 * 24dp, which is right only for full-width lines, so the fade is applied once the line overflows.
 */
@Composable
private fun SubtitleText(text: String) {
    var overflowing by remember(text) { mutableStateOf(false) }
    Text(
        text = text,
        style = TroupeTheme.typography.sheetRowSubtitle,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Clip,
        onTextLayout = { overflowing = it.hasVisualOverflow },
        modifier = if (overflowing) Modifier.fadeEnd() else Modifier,
    )
}
