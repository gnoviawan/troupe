package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import java.util.Locale

/** TalkBack's name for a row's long press, also offered as a custom action. */
const val MORE_ACTIONS_LABEL: String = "More actions"

/**
 * One chat. Its state hangs in the gutter, where it runs and what happens stand under the title. A row
 * without a note says the state in a word. TalkBack reads one sentence ([ChatRowUi.label]).
 *
 * @param modifier a list adds its own touches here, such as a swipe
 * @param look how much of it shows
 * @param raised it is the chat on the card
 * @param showAgent puts the agent's mark in front of the second line, for a list that mixes them
 */
@Composable
fun ChatRow(
    row: ChatRowUi,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)?,
    modifier: Modifier = Modifier,
    look: ChatRowLook = ChatRowLook.Full,
    raised: Boolean = false,
    showAgent: Boolean = false,
) {
    val colors = TroupeTheme.colors
    val note = row.note.takeIf { look == ChatRowLook.Full }
    ListRow(
        title = row.title,
        onClick = onClick,
        modifier = modifier.semantics {
            contentDescription = row.label
            if (onLongClick != null) {
                customActions = listOf(
                    CustomAccessibilityAction(MORE_ACTIONS_LABEL) {
                        onLongClick()
                        true
                    },
                )
            }
        },
        mark = if (look == ChatRowLook.InWords) null else mark(row),
        weight = when {
            raised || (row.unread && row.status == RowStatus.Idle) -> RowWeight.Unread
            row.status == RowStatus.Idle -> RowWeight.Old
            else -> RowWeight.Live
        },
        meta = row.time,
        strong = if (look == ChatRowLook.OneLine) null else row.place,
        quiet = if (look == ChatRowLook.OneLine) null else note ?: stateWords(row),
        quietColor = if (note != null && row.status == RowStatus.Failed) colors.destructive else Color.Unspecified,
        glyph = if (showAgent) ({ AgentGlyph(row.agentLogo, row.agentName, size = 13.dp) }) else null,
        onLongClick = onLongClick,
        onLongClickLabel = if (onLongClick != null) MORE_ACTIONS_LABEL else null,
    )
}

enum class ChatRowLook {
    /** The mark, and what happens. */
    Full,

    /** The mark and the title. */
    OneLine,

    /** The state in a word, for a card that says what happens itself. */
    InWords,
}

/** The word for the state in its colour, then the branch. */
@Composable
private fun stateWords(row: ChatRowUi): CharSequence? {
    val word = statusWord(row.status)
    val colors = TroupeTheme.colors
    val tint = when (row.status) {
        RowStatus.NeedsYou -> colors.warning
        RowStatus.Failed -> colors.destructive
        else -> colors.mutedForeground
    }
    if (word == null) return row.branch
    return buildAnnotatedString {
        withStyle(SpanStyle(color = tint)) { append(word) }
        row.branch?.let { append("  $it") }
    }
}

@Composable
private fun mark(row: ChatRowUi): RowMark? {
    val colors = TroupeTheme.colors
    return when (row.status) {
        RowStatus.NeedsYou -> RowMark.Dot(colors.warning)
        RowStatus.Working -> RowMark.Spinner()
        RowStatus.Failed -> RowMark.Glyph(TroupeIcons.AlertCircle, colors.destructive)
        RowStatus.Idle -> when {
            row.unread -> RowMark.Dot(colors.primary)
            row.pinned -> RowMark.Glyph(TroupeIcons.Pin, size = 12.dp)
            else -> null
        }
    }
}

/** The agent's logo at [size], or its initial, or the Bot glyph when the agent is unknown. */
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
