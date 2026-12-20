package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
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
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import java.util.Locale

/** TalkBack's name for a row's long press, also offered as a custom action. */
const val MORE_ACTIONS_LABEL: String = "More actions"

/**
 * One chat (`.list .row`): a 32dp agent tile, the title with a blue unread dot, a meta line that
 * starts with the status (the needs-you word, a muted spinner and "Working", or the destructive
 * "Failed") and then [ChatRowUi.meta] split by dimmed dots, and the time and diff at the end.
 * TalkBack reads one sentence ([ChatRowUi.label]); a long press, or the custom action, is
 * [onLongClick].
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ChatRow(
    row: ChatRowUi,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    val interaction = remember { MutableInteractionSource() }
    Row(
        modifier
            .fillMaxWidth()
            .background(pressedRowFill(interaction))
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onLongClickLabel = if (onLongClick != null) MORE_ACTIONS_LABEL else null,
                onLongClick = onLongClick,
                onClick = onClick,
            )
            .semantics {
                contentDescription = row.label
                if (onLongClick != null) {
                    customActions = listOf(
                        CustomAccessibilityAction(MORE_ACTIONS_LABEL) {
                            onLongClick()
                            true
                        },
                    )
                }
            }
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AgentTile(logo = row.agentLogo, name = row.agentName, tile = 32.dp, glyph = 18.dp)
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = row.title,
                    style = ShellText.rowTitle,
                    color = colors.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (row.unread) {
                    Box(
                        Modifier
                            .padding(start = 8.dp)
                            .size(7.dp)
                            .background(colors.primary, TroupeRadii.Full),
                    )
                }
            }
            MetaLine(row)
        }
        if (row.trailing != null || row.diff != null) {
            Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                row.trailing?.let { Text(text = it, style = ShellText.time, color = colors.mutedForeground, maxLines = 1) }
                row.diff?.let { DiffText(it) }
            }
        }
    }
}

@Composable
private fun MetaLine(row: ChatRowUi) {
    val colors = TroupeTheme.colors
    if (row.status == RowStatus.Idle && row.meta.isEmpty()) return
    Row(
        Modifier.padding(top = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (row.status) {
            RowStatus.NeedsYou -> NeedsYouPill(statusWord(RowStatus.NeedsYou).orEmpty())
            RowStatus.Working -> {
                TroupeSpinner(size = 13.dp, tint = colors.mutedForeground)
                Text(text = statusWord(RowStatus.Working).orEmpty(), style = ShellText.meta, color = colors.mutedForeground, maxLines = 1)
            }
            RowStatus.Failed -> {
                Box(Modifier.size(6.dp).background(colors.destructive, TroupeRadii.Full))
                Text(text = statusWord(RowStatus.Failed).orEmpty(), style = ShellText.meta, color = colors.destructive, maxLines = 1)
            }
            RowStatus.Idle -> Unit
        }
        row.meta.forEachIndexed { index, segment ->
            if (index > 0 || row.status != RowStatus.Idle) MetaDot()
            Text(
                text = segment,
                style = ShellText.meta,
                color = colors.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
    }
}

@Composable
private fun DiffText(diff: DiffStat) {
    val colors = TroupeTheme.colors
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(text = "+${diff.added}", style = ShellText.time, color = colors.diffAddedForeground, maxLines = 1)
        Text(text = "−${diff.removed}", style = ShellText.time, color = colors.destructive, maxLines = 1)
    }
}

/**
 * `.lead`: the agent's logo on a `secondary` tile with the card shadow. Without a logo the agent's
 * initial shows, or the Bot glyph when the agent is unknown.
 */
@Composable
internal fun AgentTile(logo: AgentLogoSpec?, name: String?, tile: Dp, glyph: Dp) {
    val shape = RoundedCornerShape(tile * 0.28f)
    Box(
        Modifier.size(tile).shellCard(shape, TroupeTheme.colors.secondary),
        contentAlignment = Alignment.Center,
    ) {
        AgentGlyph(logo = logo, name = name, size = glyph)
    }
}

/** The agent's logo at [size], or its placeholder. */
@Composable
internal fun AgentGlyph(logo: AgentLogoSpec?, name: String?, size: Dp) {
    if (logo == null) {
        AgentPlaceholder(name, size)
    } else {
        AgentLogo(spec = logo, size = size, placeholder = { AgentPlaceholder(name, size) })
    }
}

@Composable
private fun AgentPlaceholder(name: String?, size: Dp) {
    val colors = TroupeTheme.colors
    val letter = name?.trim()?.take(1)?.uppercase(Locale.ROOT).orEmpty()
    if (letter.isEmpty()) {
        Icon(TroupeIcons.Bot, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(size))
    } else {
        Box(Modifier.size(size), contentAlignment = Alignment.Center) {
            Text(text = letter, style = ShellText.pill, color = colors.secondaryForeground, maxLines = 1)
        }
    }
}

/**
 * `.list`: a card of [rows] split by hairlines at the text column. A tap opens the chat, a long
 * press its actions. Home's sections and the search groups share it.
 */
@Composable
internal fun ChatRowCard(rows: List<ChatRowUi>, onEvent: (ShellEvent) -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .shellCard()
            .clip(ShellCardShape),
    ) {
        rows.forEachIndexed { index, row ->
            key(row.id) {
                if (index > 0) ShellHairline(start = 58.dp)
                ChatRow(
                    row = row,
                    onClick = { onEvent(ShellEvent.SelectChat(row.id)) },
                    onLongClick = { onEvent(ShellEvent.OpenChatActions(row.id)) },
                )
            }
        }
    }
}
