package dev.usetroupe.android.feature.chat.composer

/** Models whose name or description holds every word of [query], in any order and case: "gpt 6" finds GPT-6.3 Astra. */
fun filterModels(models: List<ModelChoice>, query: String): List<ModelChoice> {
    val words = query.split(' ').filter { it.isNotEmpty() }
    return models.filter { model -> words.all { model.name.contains(it, ignoreCase = true) || model.description?.contains(it, ignoreCase = true) == true } }
}

/**
 * The model chip's spoken label: `{model}. {effort}. {agent}`. Before a chat starts on an agent whose
 * model is not known the model part says "Default model" rather than the agent's name twice.
 */
fun pillDescription(picker: ModelPickerState): String = listOfNotNull(
    spokenModel(picker),
    picker.note ?: picker.effortLabel,
    picker.agentName,
).joinToString(". ")

private fun spokenModel(picker: ModelPickerState): String = when {
    picker.models == ModelListState.UntilStart -> DEFAULT_MODEL
    picker.label == picker.model?.drawn -> picker.modelName ?: picker.label
    else -> picker.label
}

/** What the half of the chip with the model's name says, when the level beside it is a button of its own. */
internal fun modelHalfDescription(picker: ModelPickerState): String = "Model, ${spokenModel(picker)}, ${picker.agentName}"

/** What a mode that never asks lets [agentName] do on [computer], said before it is turned on. */
internal fun neverAsksWords(agentName: String, computer: String?): String =
    "$agentName will edit files and run any command on ${computer ?: "the computer"} without asking. Use it only in a folder you can lose."

/** What the mode's colour says, for TalkBack. */
internal fun modeWarning(agentId: String?, modeId: String?): String? = when {
    isRiskyMode(agentId, modeId) -> "Never asks"
    isUnknownMode(agentId, modeId) -> UNKNOWN_MODE
    else -> null
}

/** The effort follows the model name only once a model is known (`AgentModelSelector.tsx:299-301`). */
fun pillEffort(picker: ModelPickerState): String? = picker.effortLabel?.takeIf { picker.modelName != null }

/** The muted words after the label: the [ModelPickerState.note] when set (`→ Agent · next message`), else the effort. */
fun pillTail(picker: ModelPickerState): String? = picker.note ?: pillEffort(picker)
