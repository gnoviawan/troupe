package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.session.LaunchPicks
import dev.usetroupe.android.feature.chat.composer.isRiskyMode
import kotlinx.serialization.json.JsonPrimitive

/** These say something of the model or the effort. */
internal val SessionControls.known: Boolean get() = modelChoices.isNotEmpty() || thoughtLevelOption != null

/**
 * What a new chat is offered: the models and efforts of the agent's last chat ([ran]), and what
 * the phone has in the agent's [catalog] for the rest. The modes start on the agent's own one. The
 * last chat's mode is no guide to it, so Bypass is never carried over unseen; without a catalog the
 * chat is put on the mode that asks first.
 */
internal fun offered(ran: SessionControls?, catalog: SessionControls?): SessionControls {
    if (ran == null) return catalog ?: SessionControls()
    val modes = catalog?.modes ?: ran.modes?.let { modes ->
        val asks = modes.availableModes.firstOrNull { it.id == ASKS_FIRST } ?: modes.availableModes.firstOrNull { !isRiskyMode(it.id) }
        asks?.let { modes.copy(currentModeId = it.id) }
    }
    return SessionControls(
        models = if (ran.modelChoices.isEmpty()) catalog?.models else ran.models,
        modes = modes,
        configOptions = listOfNotNull(ran.modelOption ?: catalog?.modelOption, ran.thoughtLevelOption ?: catalog?.thoughtLevelOption),
    )
}

private const val ASKS_FIRST = "default"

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

/** A mode that never asks is picked anew for every chat. */
internal fun LaunchPicks.withoutRisk(): LaunchPicks = if (isRiskyMode(modeId)) copy(modeId = null) else this
