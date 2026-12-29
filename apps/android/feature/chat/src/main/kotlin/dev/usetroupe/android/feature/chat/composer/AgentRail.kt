package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.softEdges

/** The side of the sheet the agents stand at. */
internal enum class RailSide(val before: Dp, val after: Dp) {
    Start(before = 12.dp, after = 8.dp),
    End(before = 8.dp, after = 12.dp),
}

/** The one place that says which. */
internal val AgentRailSide = RailSide.Start

private val RailWidth = 68.dp
private val RailIcon = 21.dp
private val TabShape = RoundedCornerShape(15.dp)

/** The tab over the agents: what chats ran on last. */
internal const val RECENT = "Recent"

/**
 * The agents, from the bottom of the sheet up, where the thumb is. What stands beside it can change; this does not.
 *
 * @param recent whether the list beside it is the newest picks; null without that list
 */
@Composable
internal fun AgentRail(
    picker: ModelPickerState,
    recent: Boolean?,
    bottom: Dp,
    onRecent: () -> Unit,
    onAgent: (AgentChoice) -> Unit,
    onMore: (anyCanStart: Boolean) -> Unit,
    modifier: Modifier = Modifier,
    side: RailSide = AgentRailSide,
) {
    val (tabs, more) = pickerAgents(picker)
    // An agent from behind the plus stands over the others and the clock, so none of them moves for it.
    val (own, brought) = tabs.partition { it.group == AgentGroup.Ready }
    val scroll = rememberScrollState()
    Column(
        modifier
            .width(RailWidth)
            .fillMaxHeight()
            .testTag("picker-agents")
            .softEdges(scroll)
            .verticalScroll(scroll)
            .selectableGroup()
            .padding(start = side.before, end = side.after, bottom = bottom),
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.Bottom),
    ) {
        val tab = @Composable { agent: AgentChoice ->
            val picked = recent != true && agent.id == picker.pickedId
            val needs = agent.group != AgentGroup.Ready
            RailTab(
                agent.name,
                picked,
                picker.enabled,
                onClick = { onAgent(agent) },
                modifier = Modifier.testTag("picker-agent-${agent.id}").then(if (needs) Modifier.semantics { stateDescription = "Needs setting up" } else Modifier),
            ) { ink ->
                Box(Modifier.alpha(if (needs) 0.45f else 1f)) {
                    AgentLogo(agent.logo, RailIcon, tint = ink) { EntryGlyph(agent.name, null, size = RailIcon) }
                }
            }
        }
        brought.forEach { tab(it) }
        if (recent != null) {
            RailTab(RECENT, recent, picker.enabled, onRecent, Modifier.testTag("picker-recent")) { ink ->
                Icon(TroupeIcons.Clock3, contentDescription = null, tint = ink, modifier = Modifier.size(RailIcon))
            }
        }
        own.forEach { tab(it) }
        if (more.isNotEmpty() || brought.isNotEmpty()) {
            TroupeIconButton(
                TroupeIcons.Plus,
                contentDescription = MORE_AGENTS,
                onClick = { onMore(more.any { it.pickable }) },
                enabled = picker.enabled,
                size = TroupeTouch.Target,
                iconSize = RailIcon,
                tint = TroupeTheme.colors.mutedForeground,
                modifier = Modifier.testTag("picker-more-agents"),
            )
        }
    }
}

@Composable
private fun RailTab(name: String, picked: Boolean, enabled: Boolean, onClick: () -> Unit, modifier: Modifier, icon: @Composable (ink: Color) -> Unit) {
    val colors = TroupeTheme.colors
    val seen = remember { BringIntoViewRequester() }
    LaunchedEffect(picked) { if (picked) seen.bringIntoView() }
    Box(
        modifier
            .bringIntoViewRequester(seen)
            .size(TroupeTouch.Target)
            .then(if (picked) Modifier.keycap(TabShape, raised = true) else Modifier)
            .selectable(picked, interactionSource = null, indication = null, enabled = enabled, role = Role.Tab, onClick = onClick)
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) {
        icon(if (picked) colors.foreground else colors.mutedForeground)
    }
}
