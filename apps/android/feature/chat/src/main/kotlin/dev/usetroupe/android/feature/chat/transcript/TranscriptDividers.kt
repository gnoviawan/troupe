package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeEasing
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme

private val HANDOFF_PREAMBLE = Regex("^You are taking over a conversation previously handled by .+ Summary of the prior conversation:$")

/**
 * The summary without its `# Conversation handoff` header and the one-line preamble under it: the
 * chip already names both agents (`stripHandoffHeader`, `components/chat/handoff-summary.ts`).
 */
internal fun handoffSummaryBody(summary: String?): String? {
    val text = summary?.trim() ?: return null
    val body = text.removePrefix("# Conversation handoff").trimStart('\n', ' ')
    val firstBreak = body.indexOf("\n\n")
    val turns = if (firstBreak >= 0 && HANDOFF_PREAMBLE.matches(body.substring(0, firstBreak))) body.substring(firstBreak + 2) else body
    return turns.ifBlank { null }
}

/**
 * `AgentSwitchSeparator`: two hairlines round an identity chip (from glyph, name, arrow, to glyph,
 * name in medium), a chevron when there is a summary, and the summary card underneath, open by
 * default each time the chat opens. Expand and collapse run 250ms on the smooth ease, no fade.
 */
@Composable
internal fun AgentSwitchSeparator(row: TranscriptRow.AgentSwitch) {
    val colors = TroupeTheme.colors
    val reduced = TroupeTheme.reducedMotion
    val from = row.fromName ?: "previous agent"
    val to = row.toName ?: "another agent"
    val summary = remember(row.summary) { handoffSummaryBody(row.summary) }
    var open by remember(row.key) { mutableStateOf(true) }
    val angle by animateFloatAsState(
        if (open) 90f else 0f,
        animationSpec = tween(if (reduced) 0 else 250, easing = TroupeEasing.SmoothOut),
        label = "chevron",
    )
    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = 32.dp)
                .then(
                    if (summary != null) {
                        Modifier.clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                        ) { open = !open }
                    } else {
                        Modifier
                    },
                )
                .semantics {
                    contentDescription = "Handoff: $from to $to"
                    if (summary != null) stateDescription = if (open) "Expanded" else "Collapsed"
                },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Hairline(Modifier.weight(1f))
            Row(
                Modifier
                    .clip(TroupeRadii.Full)
                    .background(colors.muted.copy(alpha = 0.4f))
                    .border(1.dp, colors.border.copy(alpha = 0.6f), TroupeRadii.Full)
                    .padding(horizontal = 10.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                AgentGlyph()
                Text(from, style = TroupeTheme.typography.caption, color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 96.dp))
                Icon(TroupeIcons.ArrowRight, contentDescription = null, tint = colors.mutedForeground.copy(alpha = 0.7f), modifier = Modifier.size(11.dp))
                AgentGlyph()
                Text(
                    to,
                    style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium),
                    color = colors.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 96.dp),
                )
            }
            if (summary != null) {
                Icon(TroupeIcons.ChevronRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(13.dp).rotate(angle))
            }
            Hairline(Modifier.weight(1f))
        }
        if (summary != null) {
            AnimatedVisibility(
                visible = open,
                enter = expandVertically(tween(if (reduced) 0 else 250, easing = TroupeEasing.SmoothOut)),
                exit = shrinkVertically(tween(if (reduced) 0 else 250, easing = TroupeEasing.SmoothOut)),
            ) {
                Box(
                    Modifier
                        .padding(top = 8.dp)
                        .fillMaxWidth()
                        .heightIn(max = 160.dp)
                        .clip(TroupeRadii.MdShape)
                        .background(colors.muted.copy(alpha = 0.4f))
                        .border(1.dp, colors.border.copy(alpha = 0.5f), TroupeRadii.MdShape)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text(summary, style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                }
            }
        }
    }
}

/**
 * Stand-in for `AgentGlyph size=12`: the per-agent artwork lives in the PWA's agent icon catalog
 * and is not exported to Android yet, so this draws the Bot glyph.
 */
@Composable
private fun AgentGlyph() {
    Icon(TroupeIcons.Bot, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(12.dp))
}

@Composable
private fun Hairline(modifier: Modifier) {
    Box(modifier.height(1.dp).background(TroupeTheme.colors.border))
}

/** The "Agent reloaded" divider (`ChatMessageList.tsx:380-384`). */
@Composable
internal fun AgentReloadedDivider() {
    Row(
        Modifier.fillMaxWidth().padding(vertical = 4.dp).semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Hairline(Modifier.weight(1f))
        Text("Agent reloaded", style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground)
        Hairline(Modifier.weight(1f))
    }
}
