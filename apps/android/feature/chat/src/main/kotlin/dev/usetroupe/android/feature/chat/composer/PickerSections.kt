package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.domain.ModeReach
import dev.usetroupe.android.core.data.domain.modeReach
import java.text.Collator

/** A segmented control holds at most this many choices; a longer list falls back to a row that opens it. */
const val SEGMENT_MAX = 3

/** One choice of a segmented control. */
@Immutable
data class Segment(val value: String, val label: String, val enabled: Boolean = true)

/** One control under the agent list, in the agent's own option ids and values. */
@Immutable
sealed interface SettingRow {
    val optionId: String
    val label: String

    /** A keycap segment under its [label] (Effort). */
    @Immutable
    data class Segmented(
        override val optionId: String,
        override val label: String,
        val value: String?,
        val segments: List<Segment>,
    ) : SettingRow

    /** The mode: one row showing [valueName] that opens the mode list (B3). */
    @Immutable
    data class Mode(override val optionId: String, override val label: String, val value: String?, val valueName: String?) : SettingRow

    @Immutable
    data class Toggle(override val optionId: String, override val label: String, val checked: Boolean) : SettingRow

    /** Too many choices for a segmented control: the row shows the value and opens the list. */
    @Immutable
    data class Choices(override val optionId: String, override val label: String, val valueName: String?) : SettingRow
}

/** What the sheet's root shows, top to bottom (B1). */
@Immutable
data class PickerSheetModel(
    /** The agents that can start, A to Z, with the current one even when it cannot. */
    val agents: List<AgentChoice>,
    /** Behind "More agents": those to set up, then those to install, each A to Z. */
    val more: List<AgentChoice>,
    /** The picked agent cannot start yet: says where to set it up. */
    val hint: String?,
    val settings: List<SettingRow>,
)

/**
 * `selector-model.ts` `orderAgentTabs` and `splitAgentTabs`: Ready, then Needs setup, then
 * Install, each A to Z ignoring case and accents. Only Ready agents sit on the root; the rest go
 * behind "More agents", so a host with dozens of registry agents still shows the user's own first.
 */
fun pickerSheet(picker: ModelPickerState): PickerSheetModel {
    val collator = Collator.getInstance().apply { strength = Collator.PRIMARY }
    val ordered = picker.agents.sortedWith(compareBy<AgentChoice> { it.group.ordinal }.thenComparator { a, b -> collator.compare(a.name, b.name) })
    val (root, more) = ordered.partition { it.group == AgentGroup.Ready || it.id == picker.agentId }
    return PickerSheetModel(
        agents = root,
        more = more,
        hint = picker.agent?.let(::agentHint),
        settings = settingRows(picker.options),
    )
}

/**
 * The hint under the agent list. Installing needs the client to save the agent's launch config
 * after the host's `install_acp_agent` (`agent-setup.ts:101-147`), which this client does not do
 * yet, so the hint says where to do it instead of offering a button.
 */
fun agentHint(agent: AgentChoice): String? = when (agent.group) {
    AgentGroup.Ready -> null
    AgentGroup.Install -> "${agent.name} isn't on this computer yet. Add it in Troupe on the computer."
    AgentGroup.Setup -> "${agent.name} needs setup. Finish it in Troupe on the computer."
}

/** Effort-like choices, then the mode, then switches. */
fun settingRows(options: List<AgentOption>): List<SettingRow> {
    val choices = options.filterIsInstance<AgentOption.Choice>()
    return choices.filter { !it.isMode }.map(::choiceRow) +
        choices.filter { it.isMode }.map { SettingRow.Mode(it.id, it.label, it.value, it.current?.let { c -> modeChipLabel(c.value, c.name) }) } +
        options.filterIsInstance<AgentOption.Toggle>().map { SettingRow.Toggle(it.id, it.label, it.checked) }
}

private fun choiceRow(option: AgentOption.Choice): SettingRow =
    if (option.choices.size <= SEGMENT_MAX) {
        SettingRow.Segmented(option.id, option.label, option.value, option.choices.map { Segment(it.value, it.name, !it.unavailable) })
    } else {
        SettingRow.Choices(option.id, option.label, option.current?.name)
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
