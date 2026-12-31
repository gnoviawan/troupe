package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

/**
 * What the picked model can be set to, in the agent's own ids, values and names. It belongs to the model:
 * the next one can have another effort list, other options, or nothing. The mode belongs to the agent and
 * is [ModelPickerState.mode].
 */
@Immutable
sealed interface ModelSettings {
    /** The effort first, then the others in the agent's order. */
    val options: List<AgentOption> get() = emptyList()

    /** Nothing is known of this model yet, and the agent is being asked. What is known shows while it is asked again. */
    data object Asking : ModelSettings

    /**
     * Nothing is known, and nobody asks. [detail] is why the agent gave no answer; [canRetry] when
     * [ModelPickerEvent.AskSettings] can get one. A quick chat, and a phone that may only look, cannot ask: the chat
     * tells once it runs.
     */
    @Immutable
    data class Unknown(val detail: String? = null, val canRetry: Boolean = false) : ModelSettings

    /** The agent has said that there is nothing to set on this model. */
    data object None : ModelSettings

    /** At least one of the two is there: see [of]. */
    @Immutable
    data class Offered(
        val effort: AgentOption.Choice?,
        /** Selects ([AgentOption.Choice]) and switches ([AgentOption.Toggle]) under the agent's names: Speed, Ultracode, Context. */
        val others: List<AgentOption> = emptyList(),
    ) : ModelSettings {
        override val options: List<AgentOption> get() = listOfNotNull(effort) + others
    }

    companion object {
        fun of(effort: AgentOption.Choice?, others: List<AgentOption>): ModelSettings =
            if (effort == null && others.isEmpty()) None else Offered(effort, others)
    }
}

/** These settings with every option of [id] changed by [change]. */
internal fun ModelSettings.changed(id: String, change: (AgentOption) -> AgentOption): ModelSettings = when (this) {
    is ModelSettings.Offered -> copy(
        effort = effort?.let { if (it.id == id) change(it) as AgentOption.Choice else it },
        others = others.map { if (it.id == id) change(it) else it },
    )
    else -> this
}
