package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

/** An agent, a model and an effort that a chat ran on: one tap picks all three again. */
@Immutable
data class RecentPick(
    val agentId: String,
    val modelId: String,
    /** The model's name as the list shows it. */
    val model: String,
    /** Null when the model has none. */
    val effort: OptionChoice? = null,
)

/** What is known of the agent as a whole, whatever its picked model says of itself. */
@Immutable
data class AgentSettings(
    /** None of its models has effort levels: they come with the model, or the agent sees to it. */
    val setsEffortItself: Boolean = false,
    /** Some model has other settings, so the line for them keeps its place on one that has none. */
    val hasOthers: Boolean = false,
)

/** All the settings of the model besides its effort, when they are too many for one line. */
data object MoreSettings : ModelSheetRoute {
    override val key = "more-settings"
}

/** One line of the model list. */
@Immutable
internal sealed interface ModelRow {
    val key: String

    /** The name of a group the agent puts its models in. */
    @Immutable
    data class Heading(val title: String) : ModelRow {
        override val key = "heading:$title"
    }

    /** [count] names that begin with [word] and go on in brackets, behind one line. */
    @Immutable
    data class Family(override val key: String, val word: String, val count: Int, val open: Boolean) : ModelRow

    @Immutable
    data class Model(val model: ModelChoice) : ModelRow {
        override val key = "model:${model.id}"
    }
}

/** More names than this that share their first word and go on with a bracket fold into one line. */
private const val FAMILY_FROM = 13

private fun familyWord(model: ModelChoice): String? = model.name.substringBefore(" (", "").takeIf { it.isNotEmpty() && ' ' !in it }

private fun familyKey(group: String?, word: String) = "family:${group.orEmpty()}/$word"

/** The list as it stands on the sheet, with the families in [open] unfolded. A [query] finds the folded names too. */
internal fun modelRows(models: List<ModelChoice>, query: String = "", open: Set<String> = emptySet()): List<ModelRow> {
    val all = models.distinctBy { it.id }
    if (query.isNotBlank()) return filterModels(all, query).map(ModelRow::Model)
    val groups = all.groupBy { it.group }
    return buildList {
        groups.forEach { (group, members) ->
            if (group != null && groups.size > 1) add(ModelRow.Heading(group))
            val families = members.groupBy(::familyWord).filter { (word, names) -> word != null && names.size >= FAMILY_FROM }
            val placed = mutableSetOf<String>()
            members.forEach { model ->
                val word = familyWord(model)
                val family = families[word]
                if (word == null || family == null) {
                    add(ModelRow.Model(model))
                } else if (placed.add(word)) {
                    val key = familyKey(group, word)
                    add(ModelRow.Family(key, word, family.size, key in open))
                    if (key in open) family.forEach { add(ModelRow.Model(it)) }
                }
            }
        }
    }
}

/** The family [modelId] is folded into, so the list can open with it in view. */
internal fun familyOf(models: List<ModelChoice>, modelId: String?): String? {
    val model = models.firstOrNull { it.id == modelId } ?: return null
    val word = familyWord(model) ?: return null
    val names = models.distinctBy { it.id }.count { it.group == model.group && familyWord(it) == word }
    return if (names >= FAMILY_FROM) familyKey(model.group, word) else null
}

/** The settings besides the effort that there is something to pick in. */
internal val ModelSettings.otherSettings: List<AgentOption>
    get() = (this as? ModelSettings.Offered)?.others.orEmpty().filter { it !is AgentOption.Choice || it.choices.isNotEmpty() }

/** "Ultracode off, Agent Default". */
internal fun settingsSummary(options: List<AgentOption>): String = options.joinToString(", ") {
    when (it) {
        is AgentOption.Choice -> "${it.label} ${it.current?.name ?: it.value}"
        is AgentOption.Toggle -> "${it.label} ${if (it.checked) "on" else "off"}"
    }
}

/** What stands in the track of the effort when there are no levels to pick. */
internal fun noLevels(picker: ModelPickerState): String = when (val settings = picker.settings) {
    is ModelSettings.Unknown -> settings.detail ?: "You can set it once the chat runs"
    else ->
        if (picker.agentSettings.setsEffortItself || picker.models == ModelListState.NoChoice) "${picker.agentName} sets the effort itself" else "This model has no effort levels"
}
