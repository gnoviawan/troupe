package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.askingMode
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.isRiskyMode
import kotlinx.serialization.json.JsonPrimitive

/** These say something of the model or the effort. */
internal val SessionControls.known: Boolean get() = modelChoices.isNotEmpty() || thoughtLevelOption != null

/**
 * What a new chat is offered: the models and efforts of the agent's last chat ([ran]), and what
 * the phone has in the agent's [catalog] for the rest. The modes start on the agent's own one. The
 * last chat's mode is no guide to it, so Bypass is never carried over unseen; without a catalog the
 * chat is put on a mode of [agent] that is known to ask, and on [NO_MODE] when there is none.
 */
internal fun offered(agent: String?, ran: SessionControls?, catalog: SessionControls?): SessionControls {
    if (ran == null) return catalog ?: SessionControls()
    val modes = catalog?.modes ?: ran.modes?.let { it.copy(currentModeId = askingMode(agent, it.availableModes)?.id ?: NO_MODE) }
    return SessionControls(
        models = if (ran.modelChoices.isEmpty()) catalog?.models else ran.models,
        modes = modes,
        configOptions = listOfNotNull(ran.modelOption ?: catalog?.modelOption, ran.thoughtLevelOption ?: catalog?.thoughtLevelOption),
    )
}

/** Nobody knows the mode the agent starts in: no chip names it, and none is sent. */
private const val NO_MODE = ""

/** These controls with this launcher's picks over them. A pick the agent does not offer any more is dropped. */
internal fun SessionControls.with(picks: LaunchPicks): SessionControls {
    val model = picks.modelId?.takeIf { id -> modelChoices.any { it.first == id } }
    val effortId = thoughtLevelOption?.id
    val effort = picks.effort?.takeIf { value -> thoughtLevelOption?.flatOptions.orEmpty().any { it.value == value } }
    val mode = picks.modeId?.takeIf { id -> modes?.availableModes.orEmpty().any { it.id == id } }
    return SessionControls(
        models = models?.let { it.copy(currentModelId = model ?: it.currentModelId) },
        modes = modes?.let { it.copy(currentModeId = mode ?: it.currentModeId) },
        configOptions = listOfNotNull(modelOption, thoughtLevelOption).map { option ->
            val pick = if (option.id == effortId) effort else model
            if (pick == null) option else option.copy(currentValue = JsonPrimitive(pick))
        },
    )
}

/** A mode that never asks is picked anew for every chat. [entries] say which agent a config the reader made stands for. */
internal fun LaunchPicks.withoutRisk(entries: List<ComposerAgentEntry>): LaunchPicks {
    val agent = entries.firstOrNull { it.configId == agentId }?.templateId ?: agentId
    return if (isRiskyMode(agent, modeId)) copy(modeId = null) else this
}

/** What the agent said when it was asked what it offers. */
internal sealed interface Ask {
    data object Asking : Ask

    data class Failed(val message: String?) : Ask
}

/** An agent that does not start often waits for a sign-in, and that is on the Agents page. */
internal const val OPEN_AGENTS = "Open Agents"

/** The model list while the agent is asked for it, and when it did not answer. */
internal fun ModelPickerState.asking(ask: Ask?): ModelPickerState = when {
    ask == null || models is ModelListState.Loaded -> this
    ask is Ask.Failed -> copy(models = ModelListState.Failed("$agentName did not list its models", ask.message, listOf("Try again", OPEN_AGENTS)))
    else -> copy(models = ModelListState.Loading())
}
