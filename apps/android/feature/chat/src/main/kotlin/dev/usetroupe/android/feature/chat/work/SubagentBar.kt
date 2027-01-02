package dev.usetroupe.android.feature.chat.work

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RaisedCard
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom

/**
 * What stands where a chat has its input, on a subagent: only its agent writes to it. The line that says what runs is
 * on the same surface, and under it who this belongs to, with Stop while it runs. The screen asks before [onStop]
 * acts. With neither a [dock] nor [running] there is nothing.
 */
@Composable
fun SubagentBar(
    dock: WorkDock?,
    agentName: String?,
    running: Boolean,
    canStop: Boolean,
    stopping: Boolean,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (dock == null && !running) return
    val colors = TroupeTheme.colors
    RaisedCard(modifier.padding(top = 6.dp, bottom = 8.dp), shape = TroupeRadii.DockShape) {
        dock?.let { WorkLineRow(it.line, it.onOpen, if (running) Modifier.hairlineBottom(colors.border) else Modifier) }
        if (running) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 52.dp).padding(start = TroupeLayout.RaisedInset, end = 8.dp, top = 6.dp, bottom = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "Part of ${possessive(agentName ?: "the agent")} turn. You can only read it.",
                    style = TroupeTheme.typography.listSecond,
                    color = colors.mutedForeground,
                    modifier = Modifier.weight(1f),
                )
                if (canStop) {
                    TroupeButton(
                        text = if (stopping) "Stopping…" else "Stop",
                        onClick = onStop,
                        variant = TroupeButtonVariant.Secondary,
                        size = TroupeButtonSize.PhoneSmall,
                        enabled = !stopping,
                    )
                }
            }
        }
    }
}

/** "Claude Code's", "the agent's". */
internal fun possessive(name: String): String = if (name.endsWith("s")) "$name'" else "$name's"
