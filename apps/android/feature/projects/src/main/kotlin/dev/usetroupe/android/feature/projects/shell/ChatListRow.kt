package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ListRow
import dev.usetroupe.android.core.design.RowMark
import dev.usetroupe.android.core.design.RowWeight
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * A chat in a list: its state in the gutter, the title and the time, then where it lives and the
 * state in words. [showAgent] puts the agent's mark in front, for a list that mixes them.
 */
@Composable
fun ChatListRow(row: ChatRowUi, onClick: () -> Unit, onLongClick: () -> Unit, modifier: Modifier = Modifier, showAgent: Boolean = false) {
    val colors = TroupeTheme.colors
    val word = statusWord(row.status)
    ListRow(
        title = row.title,
        onClick = onClick,
        modifier = modifier,
        mark = when {
            row.status == RowStatus.NeedsYou -> RowMark.Dot(colors.warning)
            row.status == RowStatus.Failed -> RowMark.Glyph(TroupeIcons.AlertCircle, colors.destructive)
            row.status == RowStatus.Working -> RowMark.Spinner()
            row.unread -> RowMark.Dot(colors.primary, label = "Unread")
            else -> null
        },
        weight = when {
            row.unread -> RowWeight.Unread
            row.status == RowStatus.Idle -> RowWeight.Old
            else -> RowWeight.Live
        },
        meta = row.trailing,
        strong = row.meta.joinToString(", ").ifEmpty { null },
        quiet = if (word == null && row.branch == null) {
            null
        } else {
            buildAnnotatedString {
                val tone = when (row.status) {
                    RowStatus.NeedsYou -> colors.warning
                    RowStatus.Failed -> colors.destructive
                    else -> colors.mutedForeground
                }
                word?.let { withStyle(SpanStyle(color = tone)) { append(it) } }
                row.branch?.let { append(if (word == null) it else "  $it") }
            }
        },
        glyph = if (showAgent) {
            { AgentGlyph(logo = row.agentLogo, name = row.agentName, size = 13.dp) }
        } else {
            null
        },
        onLongClick = onLongClick,
        onLongClickLabel = MORE_ACTIONS_LABEL,
    )
}
