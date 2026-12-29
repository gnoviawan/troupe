package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.domain.ModeReach
import dev.usetroupe.android.core.data.domain.modeReach
import java.text.Collator

/** The agents of the model sheet. */
@Immutable
data class PickerAgents(
    /** On the sheet itself: the agents that can start, A to Z, with the current one even when it cannot. */
    val ready: List<AgentChoice>,
    /** Behind the plus: those to set up, then those to install, each A to Z. */
    val more: List<AgentChoice>,
)

/**
 * `selector-model.ts` `orderAgentTabs` and `splitAgentTabs`: Ready, then Needs setup, then
 * Install, each A to Z ignoring case and accents. So a host with dozens of registry agents still
 * shows the user's own first.
 */
fun pickerAgents(picker: ModelPickerState): PickerAgents {
    val collator = Collator.getInstance().apply { strength = Collator.PRIMARY }
    val ordered = picker.agents.sortedWith(compareBy<AgentChoice> { it.group.ordinal }.thenComparator { a, b -> collator.compare(a.name, b.name) })
    val (ready, more) = ordered.partition { it.group == AgentGroup.Ready || it.id == picker.agentId || it.id == picker.armedId }
    return PickerAgents(ready, more)
}

/** In place of the models of an agent that cannot start: why. */
fun agentHint(agent: AgentChoice): String? = when (agent.group) {
    AgentGroup.Ready -> null
    AgentGroup.Install -> "It is not on this computer yet."
    AgentGroup.Setup -> "It is on this computer and not set up yet."
}

/** The agent runs everything without asking in this mode, by the host's list ([modeReach]). */
fun isRiskyMode(agentId: String?, modeId: String?): Boolean = modeId != null && modeReach(agentId, modeId) == ModeReach.NeverAsks

/** This app cannot tell whether the mode asks: it is shown with the warning colour and [UNKNOWN_MODE]. */
fun isUnknownMode(agentId: String?, modeId: String?): Boolean = !modeId.isNullOrEmpty() && modeReach(agentId, modeId) == ModeReach.Unknown

/** The words for a mode this app cannot judge. */
const val UNKNOWN_MODE = "May not ask first"

/** The line under a mode: the agent's own words, and a warning when this app cannot judge it. */
fun modeDetail(agentId: String?, modeId: String, description: String?): String? =
    listOfNotNull(UNKNOWN_MODE.takeIf { isUnknownMode(agentId, modeId) }, description).joinToString(". ").ifEmpty { null }

/**
 * The event a choice pick sends: a mode that never asks needs a yes, unless the agent is in one
 * already; the current value does nothing. Null means no change.
 */
fun optionPick(option: AgentOption.Choice, value: String, agentId: String?): ModelPickerEvent? = when {
    value == option.value -> null
    option.isMode && isRiskyMode(agentId, value) && !isRiskyMode(agentId, option.value) -> ModelPickerEvent.RequestBypass(option.id, value)
    else -> ModelPickerEvent.SetOption(option.id, value)
}
