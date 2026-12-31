package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AskResult
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ControlPick
import dev.usetroupe.android.core.data.domain.RefusedPick
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.askingMode
import dev.usetroupe.android.core.data.domain.effortNames
import dev.usetroupe.android.core.data.domain.modeState
import dev.usetroupe.android.core.data.domain.modelSettings
import dev.usetroupe.android.core.data.domain.settingsOf
import dev.usetroupe.android.core.data.domain.switchValues
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.core.data.session.ModelUsesStore
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.ModelSettings
import dev.usetroupe.android.feature.chat.composer.drawnModelNames
import dev.usetroupe.android.feature.chat.composer.isRiskyMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.JsonPrimitive

/** These say something of the model or the effort. */
internal val SessionControls.known: Boolean get() = modelChoices.isNotEmpty() || thoughtLevelOption != null

/**
 * What a new chat runs with: the models of the agent's last chat ([ran]), what the phone has in the
 * agent's [catalog] for the rest, and this launcher's [picks] over them. A pick the agent does not offer
 * any more is dropped. The settings are those of the model that is picked: what was [chosen] for it here or
 * in this project, else what it last [ranWith] anywhere, else as the last chat had them, else the model's own.
 */
internal fun launchControls(
    agent: String?,
    ran: SessionControls?,
    catalog: AgentCatalog?,
    picks: LaunchPicks,
    ranWith: (modelId: String) -> Map<String, JsonPrimitive>,
    chosen: (modelId: String) -> Map<String, JsonPrimitive>,
): SessionControls {
    val from = offered(agent, ran, catalog?.controls)
    val model = picks.modelId?.takeIf { id -> from.modelChoices.any { it.first == id } } ?: from.currentModelId
    val mode = picks.modeId?.takeIf { id -> from.modes?.availableModes.orEmpty().any { it.id == id } }
    val last = ran?.settingsOf(model)
    // One without a time is only the part of the settings that an older app kept, and what holds for any
    // model comes from a session that named none: the last chat, which was on this one, knows better.
    val options = catalog?.settings?.get(model.orEmpty())?.takeIf { it.at > 0 }?.options ?: last ?: catalog?.settingsOf(model)?.options
    val mine = model?.let(chosen).orEmpty()
    val before = model?.let(ranWith).orEmpty()
    val level = picks.oldLevelOf(model)
    return SessionControls(
        models = from.models?.let { it.copy(currentModelId = model ?: it.currentModelId) },
        modes = from.modes?.let { it.copy(currentModeId = mode ?: it.currentModeId) },
        configOptions = listOfNotNull(from.modelOption?.let { if (model == null) it else it.copy(currentValue = JsonPrimitive(model)) }) +
            options.orEmpty().map { option ->
                option.on(mine[option.id])
                    ?: option.on(level?.takeIf { option.category == ConfigOptionCategory.ThoughtLevel })
                    ?: option.on(before[option.id])
                    ?: option.on(last?.firstOrNull { it.id == option.id }?.currentValue as? JsonPrimitive)
                    ?: option
            },
        settingsUnknown = model != null && options == null,
    )
}

/** The level an older app saved for this project, if it is one of [modelId]. */
internal fun LaunchPicks.oldLevelOf(modelId: String?): JsonPrimitive? = effort?.takeIf { this.modelId == null || this.modelId == modelId }?.let(::JsonPrimitive)

/** This option set to [value]; null when it does not have that one. */
private fun SessionConfigOption.on(value: JsonPrimitive?): SessionConfigOption? =
    value?.takeIf { if (type == SessionConfigOption.TYPE_BOOLEAN) !it.isString else flatOptions.any { offered -> offered.value == it.content } }
        ?.let { copy(currentValue = it) }

/**
 * The models and modes for a new chat. The modes start on the agent's own one. The last chat's mode is no
 * guide to it, so Bypass is never carried over unseen; without a catalog the chat is put on a mode of
 * [agent] that is known to ask, and on [NO_MODE] when there is none.
 */
private fun offered(agent: String?, ran: SessionControls?, catalog: SessionControls?): SessionControls {
    val modes = catalog?.modeState ?: ran?.modeState?.let { it.copy(currentModeId = askingMode(agent, it.availableModes)?.id ?: NO_MODE) }
    return SessionControls(
        models = if (ran == null || ran.modelChoices.isEmpty()) catalog?.models else ran.models,
        modes = modes,
        configOptions = listOfNotNull(ran?.modelOption ?: catalog?.modelOption),
    )
}

/** Nobody knows the mode the agent starts in: no chip names it, and none is sent. */
private const val NO_MODE = ""

/** The settings [picker] shows, as the agent wants them told; [controls] say what a switch stands for. */
internal fun settingsShown(picker: ModelPickerState, controls: SessionControls): List<Pair<String, JsonPrimitive>> = picker.settings.options.mapNotNull { option ->
    val value = when (option) {
        is AgentOption.Choice -> JsonPrimitive(option.value)
        is AgentOption.Toggle -> controls.switched(option.id, option.checked)
    }
    value?.let { option.id to it }
}

/** What the switch [optionId] is set to for [on]; null when the agent has no such switch. */
internal fun SessionControls.switched(optionId: String, on: Boolean): JsonPrimitive? =
    configOptions.firstOrNull { it.id == optionId }?.switchValues?.let { (yes, no) -> if (on) yes else no }

/** What a chat with these controls runs on, to remember; null while that is not known. [catalog] is what is known of the agent. */
internal fun SessionControls.use(hostId: String, agentId: String, catalog: AgentCatalog?): ModelUse? {
    val model = currentModelId?.takeUnless { settingsUnknown } ?: return null
    val level = thoughtLevelOption
    val effort = level?.flatOptions?.firstOrNull { it.value == (level.currentValue as? JsonPrimitive)?.content }?.name
    val name = drawnNames(catalog)[model] ?: model
    return ModelUse(hostId, agentId, model, name, effort, level?.id, modelSettings.mapNotNull { option -> (option.currentValue as? JsonPrimitive)?.let { option.id to it } }.toMap())
}

/** A level the agent [refused] would be refused again, so it goes from the recent picks. One without an answer stays. */
internal suspend fun ModelUsesStore.drop(refused: RefusedPick, hostId: String, agentId: String, modelId: String?) {
    val level = refused.pick as? ControlPick.Option ?: return
    if (!refused.byAgent) return
    forget { it.hostId == hostId && it.agentId == agentId && it.modelId == modelId && it.effortId == level.id && it.settings[level.id] == level.value }
}

/** The name of each model as it is drawn, by model id. */
internal fun SessionControls.drawnNames(catalog: AgentCatalog?): Map<String, String> {
    val models = modelChoices
    val current = currentModelId
    val levels = models.map { (id) -> catalog?.effortNames(id).orEmpty() + if (id == current) effortNames else emptyList() }
    return models.map { it.first }.zip(drawnModelNames(models.map { it.second }, levels)).toMap()
}

/** A mode that never asks is picked anew for every chat. [entries] say which agent a config the reader made stands for. */
internal fun LaunchPicks.withoutRisk(entries: List<ComposerAgentEntry>): LaunchPicks {
    val agent = entries.firstOrNull { it.configId == agentId }?.templateId ?: agentId
    return if (isRiskyMode(agent, modeId)) copy(modeId = null) else this
}

/** What came of asking an agent what it offers. */
internal sealed interface Ask {
    /** Each question has its own, so an earlier one that ends does not end a later one for the same model. */
    class Asking : Ask

    data class Failed(val message: String?) : Ask
}

/** What was asked: [modelId] of an agent, or null for the one it starts on. [soon]: what to ask it is still looked up. */
internal data class AskKey(val hostId: String?, val agentId: String, val modelId: String?, val soon: Boolean = false)

/** How it stands with the question for [modelId]. What is said of it does not hold any more once the agent is about to be asked. */
internal fun Map<AskKey, Ask>.of(hostId: String?, agentId: String, modelId: String?): Ask? =
    this[AskKey(hostId, agentId, modelId = null, soon = true)] ?: this[AskKey(hostId, agentId, modelId)]

/** What the agents are asked now for one screen, and what they did not answer. What they did answer is in the catalogs. */
internal class Asks {
    private val all = MutableStateFlow<Map<AskKey, Ask>>(emptyMap())
    val now: StateFlow<Map<AskKey, Ask>> = all.asStateFlow()
    private var newest: AskKey? = null

    /**
     * Looks up with [find] what to ask [agentId], which can wait for the computer. Meanwhile the page says that the
     * agent is asked: it would say that it could not be, before anybody tried.
     */
    suspend fun <T> soon(hostId: String?, agentId: String, find: suspend () -> T): T {
        val key = AskKey(hostId, agentId, modelId = null, soon = true)
        val mine = Ask.Asking()
        all.update { it + (key to mine) }
        try {
            return find()
        } finally {
            all.update { if (it[key] === mine) it - key else it }
        }
    }

    /**
     * Asks [question] for [key]; null when that is on its way already. One that others were asked after is not: they go
     * first. The question is told whether it is still the one for its key.
     */
    suspend fun ask(key: AskKey, question: suspend (isCurrent: () -> Boolean) -> AskResult?): AskResult? {
        if (key == newest && all.value[key] is Ask.Asking) return null
        newest = key
        val mine = Ask.Asking()
        all.update { it + (key to mine) }
        var answer: AskResult? = null
        try {
            answer = question { all.value[key] === mine }
        } finally {
            val failed = (answer as? AskResult.Failed)?.let { Ask.Failed(it.message) }
            all.update { if (it[key] !== mine) it else if (failed == null) it - key else it + (key to failed) }
        }
        return answer
    }
}

/** An agent that does not start often waits for a sign-in, and that is on the Agents page. */
internal const val OPEN_AGENTS = "Open Agents"

/** The list of models, or the settings of the picked one, while the agent is asked for it, and when it did not answer. */
internal fun ModelPickerState.asking(hostId: String?, asks: Map<AskKey, Ask>): ModelPickerState {
    val list = models as? ModelListState.Loaded ?: return copy(
        models = asks.filterKeys { it.hostId == hostId && it.agentId == agentId }.values.let { mine ->
            val failed = mine.firstNotNullOfOrNull { it as? Ask.Failed }
            when {
                mine.any { it is Ask.Asking } -> ModelListState.Loading()
                failed != null -> ModelListState.Failed("$agentName did not list its models", failed.message, listOf("Try again", OPEN_AGENTS))
                else -> models
            }
        },
    )
    return askingSettings(asks.of(hostId, agentId, list.currentModelId))
}

/** The settings while the agent is asked for them. What is known already shows meanwhile. */
internal fun ModelPickerState.askingSettings(ask: Ask?): ModelPickerState = if (settings !is ModelSettings.Unknown) {
    this
} else {
    copy(
        settings = when (ask) {
            null -> settings
            is Ask.Asking -> ModelSettings.Asking
            is Ask.Failed -> ModelSettings.Unknown(ask.message, canRetry = true)
        },
    )
}
