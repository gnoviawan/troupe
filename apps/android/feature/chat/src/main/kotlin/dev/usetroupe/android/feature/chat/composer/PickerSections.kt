package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

/** The agent row holds four tiles (`c-agents`: four columns). */
const val AGENT_TILE_COLUMNS = 4

/** A segmented control holds at most this many choices; a longer list falls back to a row that opens it. */
const val SEGMENT_MAX = 3

/** The model search shows past this many models, or while a search is typed. */
const val MODEL_SEARCH_THRESHOLD = 12

/** One agent tile: the logo, the name, the keycap when [current], a download badge when [needsInstall]. */
@Immutable
data class AgentTile(val agent: AgentChoice, val current: Boolean) {
    val needsInstall: Boolean get() = agent.group == AgentGroup.Install
}

/** The agent row: up to [AGENT_TILE_COLUMNS] tiles, the last one `More agents` when [more]. */
@Immutable
data class AgentRow(val tiles: List<AgentTile>, val more: Boolean)

/** One choice of a segmented control. */
@Immutable
data class Segment(val value: String, val label: String, val enabled: Boolean = true)

/** One row of the sheet's Settings group, in the agent's own option ids and values. */
@Immutable
sealed interface SettingRow {
    val optionId: String
    val label: String

    /**
     * A segmented control. [inline] puts [label] on the left (Effort); otherwise the control
     * spans the row and [label] is only spoken (Mode). No segment is picked when [value] is not
     * one of [segments] (a risky mode is on).
     */
    @Immutable
    data class Segmented(
        override val optionId: String,
        override val label: String,
        val value: String?,
        val segments: List<Segment>,
        val inline: Boolean,
    ) : SettingRow

    /** A risky mode split out of the mode control: a warning dot and `Risky`; a tap asks first. */
    @Immutable
    data class Bypass(override val optionId: String, override val label: String, val value: String, val on: Boolean) : SettingRow

    @Immutable
    data class Toggle(override val optionId: String, override val label: String, val checked: Boolean) : SettingRow

    /** Too many choices for a segmented control: the row shows the value and opens the list. */
    @Immutable
    data class Choices(override val optionId: String, override val label: String, val valueName: String?) : SettingRow
}

/** What the sheet's root shows, top to bottom (`c-agent-picker`). */
@Immutable
data class PickerSheetModel(
    val agents: AgentRow,
    /** The picked agent cannot start yet: says where to set it up. */
    val hint: String?,
    val showSearch: Boolean,
    val settings: List<SettingRow>,
)

fun pickerSheet(picker: ModelPickerState): PickerSheetModel {
    val modelCount = (picker.models as? ModelListState.Loaded)?.models?.size ?: 0
    return PickerSheetModel(
        agents = agentRow(picker.agents, picker.viewingAgentId),
        hint = picker.viewingAgent?.let(::agentHint),
        showSearch = picker.query.isNotEmpty() || modelCount > MODEL_SEARCH_THRESHOLD,
        settings = if (picker.query.isBlank()) settingRows(picker.options) else emptyList(),
    )
}

/**
 * Ready agents first, then those that need setup, then those to install. When they do not fit,
 * the last tile is `More agents`, and the current agent takes the slot before it if it would
 * otherwise be hidden.
 */
fun agentRow(agents: List<AgentChoice>, currentId: String): AgentRow {
    val ordered = AgentGroup.entries.flatMap { group -> agents.filter { it.group == group } }
    val more = ordered.size > AGENT_TILE_COLUMNS
    var shown = if (more) ordered.take(AGENT_TILE_COLUMNS - 1) else ordered
    val current = ordered.firstOrNull { it.id == currentId }
    if (current != null && current !in shown) shown = shown.dropLast(1) + current
    return AgentRow(shown.map { AgentTile(it, it.id == currentId) }, more)
}

/**
 * The hint under the agent row. This client installs no agents and signs in to none (the
 * launcher banner, `ChatMapping.banner`), so the hint says where to do it instead of offering a
 * button.
 */
fun agentHint(agent: AgentChoice): String? = when (agent.group) {
    AgentGroup.Ready -> null
    AgentGroup.Install -> "${agent.name} isn't on this computer yet. Add it in Troupe on the computer."
    AgentGroup.Setup -> "${agent.name} needs setup. Finish it in Troupe on the computer."
}

/** Effort-like choices, then the mode and its risky choices, then switches. */
fun settingRows(options: List<AgentOption>): List<SettingRow> {
    val choices = options.filterIsInstance<AgentOption.Choice>()
    return choices.filter { !it.isMode }.map(::choiceRow) +
        choices.filter { it.isMode }.flatMap(::modeRows) +
        options.filterIsInstance<AgentOption.Toggle>().map { SettingRow.Toggle(it.id, it.label, it.checked) }
}

private fun choiceRow(option: AgentOption.Choice): SettingRow =
    if (option.choices.size <= SEGMENT_MAX) {
        SettingRow.Segmented(option.id, option.label, option.value, option.choices.map { Segment(it.value, it.name, !it.unavailable) }, inline = true)
    } else {
        SettingRow.Choices(option.id, option.label, option.current?.name)
    }

private fun modeRows(option: AgentOption.Choice): List<SettingRow> {
    val (risky, safe) = option.choices.partition { isRiskyMode(it.value) }
    val control = when {
        safe.isEmpty() -> null
        safe.size <= SEGMENT_MAX -> SettingRow.Segmented(
            option.id,
            option.label,
            option.value,
            safe.map { Segment(it.value, modeChipLabel(it.value, it.name), !it.unavailable) },
            inline = false,
        )
        else -> SettingRow.Choices(option.id, option.label, option.current?.takeIf { it in safe }?.let { modeChipLabel(it.value, it.name) })
    }
    return listOfNotNull(control) + risky.filter { !it.unavailable }.map { SettingRow.Bypass(option.id, it.name, it.value, on = it.value == option.value) }
}

/** `bypassPermissions` and its kin: run everything without asking (`mode-menu.tsx:34-47`). */
fun isRiskyMode(modeId: String?): Boolean = modeRisk(modeId) == ModeRisk.Danger

/**
 * The event a choice pick sends: a risky mode asks first; the current value does nothing.
 * Null means no change.
 */
fun optionPick(option: AgentOption.Choice, value: String): ModelPickerEvent? = when {
    value == option.value -> null
    option.isMode && isRiskyMode(value) -> ModelPickerEvent.RequestBypass(option.id, value)
    else -> ModelPickerEvent.SetOption(option.id, value)
}
