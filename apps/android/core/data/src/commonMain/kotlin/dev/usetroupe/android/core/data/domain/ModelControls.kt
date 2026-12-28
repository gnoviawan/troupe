package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionMode
import dev.usetroupe.android.core.model.SessionModeState
import kotlinx.serialization.json.JsonPrimitive

/** A boolean, or a choice with something to choose (`isUsableConfigOption`, `chat-input-bar-config.ts`). */
private val SessionConfigOption.usable: Boolean get() = type == SessionConfigOption.TYPE_BOOLEAN || flatOptions.isNotEmpty()

/** Whether this option holds the mode of an agent that has no modes of its own. */
internal val SessionConfigOption.isMode: Boolean get() = category == ConfigOptionCategory.Mode || (category == null && id == "mode")

/** The option to set the mode with; null when the agent has modes of its own (`filterDuplicateModeConfigOptions`). */
val SessionControls.modeOption: SessionConfigOption?
    get() = if (modes?.availableModes.isNullOrEmpty()) configOptions.firstOrNull { it.isMode && it.flatOptions.isNotEmpty() } else null

/** The mode the agent is in and the others it has, also of an agent that says it with an option only. */
val SessionControls.modeState: SessionModeState?
    get() = modeOption?.let { option ->
        SessionModeState(option.currentValue.asString().orEmpty(), option.flatOptions.map { SessionMode(it.value, it.name, it.description) })
    } ?: modes

/**
 * What the current model can be set to: the effort, then every other option of the agent but the model and the mode.
 * Any of them can come, go or change its values with the model (`isScopedOption`, `composer-options.ts`). A second
 * effort is left out (`dropDuplicateSingletonConfigOptions`), and so is an option that decides when the agent asks:
 * the desktop lists that one among the others, but here nothing would warn before it is turned off.
 */
val SessionControls.modelSettings: List<SessionConfigOption>
    get() = listOfNotNull(thoughtLevelOption?.takeIf { it.usable }) +
        configOptions.filter { it.category != ConfigOptionCategory.Model && it.category != ConfigOptionCategory.ThoughtLevel && !it.isMode && !decidesApproval(it.id) && it.usable }

/** What [modelId] can be set to; null when a session with these controls does not say. An agent without a model option has the same settings on every model. */
fun SessionControls.settingsOf(modelId: String?): List<SessionConfigOption>? =
    modelSettings.takeIf { configOptions.isNotEmpty() && (modelOption == null || currentModelId == modelId) }

/** The name of the group the agent's option puts each model in, by model id. */
val SessionControls.modelGroups: Map<String, String>
    get() = modelOption?.options.orEmpty().filterIsInstance<ConfigSelectEntry.Group>()
        .flatMap { group -> group.options.map { it.value to group.name } }.toMap()

/** Some agents say the effort in the id of the model, as in `gpt-5.5[context=272k,reasoning=medium]`. */
private val EFFORT_IN_ID = Regex("""\[(.*,)?(effort|reasoning|reasoning_effort)=""")

/** Whether the effort goes with the model, so that nobody sets it next to one. */
internal val SessionControls.effortInModel: Boolean get() = modelChoices.any { (id) -> EFFORT_IN_ID.containsMatchIn(id) }

/** The names of the efforts this agent has on its current model. */
val SessionControls.effortNames: List<String> get() = thoughtLevelOption?.flatOptions.orEmpty().map { it.name }

private val ON = setOf("on", "true", "enabled", "1")
private val OFF = setOf("off", "false", "disabled", "0")

/** What this option is set to for on, and for off; null when it is no switch (`isBinaryOnOffOption`). */
val SessionConfigOption.switchValues: Pair<JsonPrimitive, JsonPrimitive>?
    get() {
        if (type == SessionConfigOption.TYPE_BOOLEAN) return JsonPrimitive(true) to JsonPrimitive(false)
        val values = flatOptions.takeIf { it.size == 2 } ?: return null
        fun of(words: Set<String>) = values.firstOrNull { it.value.lowercase() in words || it.name.lowercase() in words }?.value
        val on = of(ON) ?: return null
        val off = of(OFF)?.takeIf { it != on } ?: return null
        return JsonPrimitive(on) to JsonPrimitive(off)
    }
