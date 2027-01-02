package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.ShimmerText
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.LocalWorkEnvironment
import dev.usetroupe.android.feature.chat.work.formatStepDuration

/** "Claude Code is thinking", "Starting Claude Code…"; a chat whose agent is unknown says "the agent". */
internal fun thinkingLabel(agent: TranscriptAgent?, step: ThinkingStep = ThinkingStep.Replying): String = when (step) {
    ThinkingStep.Connecting -> "Waiting for the connection…"
    is ThinkingStep.StartingAgent -> "Starting ${step.agent?.name ?: "the agent"}…"
    ThinkingStep.ReadingChats -> "Reading the chats you named…"
    ThinkingStep.ReadingConnectors -> "Waiting for the list of connectors…"
    ThinkingStep.Replying -> "${agent?.name ?: "The agent"} is thinking"
}

/** The counting time after the label, "3s", "1m 12s"; null until both ends are known. */
internal fun thinkingElapsed(thinking: Thinking, nowMs: Long): String? {
    val start = thinking.startedAtMs ?: return null
    if (nowMs <= 0) return null
    return formatStepDuration((nowMs - start).coerceAtLeast(0))
}

/**
 * The row under the user's message until the first reply text or step arrives (mockup
 * `c-thinking`): a blue live dot, the agent's logo, "<Agent> is thinking" and "· 3s". It sits
 * where the reply's first line will, so the first words replace it without a jump. Before that it
 * says what the message still waits for, shimmering, with no time ([ThinkingStep]).
 *
 * The time reads the work surface's clock ([LocalWorkEnvironment]), which ticks every second while
 * the turn runs, so it agrees with the turn header that takes over once steps arrive.
 */
@Composable
internal fun ThinkingRow(thinking: Thinking, agent: TranscriptAgent?, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    val label = thinkingLabel(agent, thinking.step)
    val elapsed = thinkingElapsed(thinking, LocalWorkEnvironment.current.nowMs)
    Row(
        modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .heightIn(min = 32.dp)
            .semantics(mergeDescendants = true) { contentDescription = if (elapsed != null) "$label, $elapsed" else label },
        horizontalArrangement = Arrangement.spacedBy(9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LiveDot()
        val logo = ((thinking.step as? ThinkingStep.StartingAgent)?.agent ?: agent)?.logo
        if (logo != null) {
            AgentLogo(logo, size = 16.dp, placeholder = { AgentPlaceholder() })
        } else {
            AgentPlaceholder()
        }
        if (thinking.step == ThinkingStep.Replying) {
            Text(
                label,
                style = TroupeTheme.typography.body,
                color = colors.secondaryForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        } else {
            ShimmerText(label, Modifier.weight(1f, fill = false), style = TroupeTheme.typography.body)
        }
        if (elapsed != null) {
            Text("· $elapsed", style = TroupeTheme.typography.numeric, color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/** A 7dp `primary` dot with a 3dp halo at 18%: live work, the one place blue marks status. */
@Composable
private fun LiveDot() {
    val primary = TroupeTheme.colors.primary
    Box(Modifier.size(13.dp).background(primary.copy(alpha = 0.18f), TroupeRadii.Full), contentAlignment = Alignment.Center) {
        Box(Modifier.size(7.dp).background(primary, TroupeRadii.Full))
    }
}

@Composable
private fun AgentPlaceholder() {
    Icon(TroupeIcons.Bot, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(16.dp))
}
