package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/** All that [ChatMapping.picker] is made of. */
data class PickerSource(
    val agentKey: String,
    val agentName: String,
    val controls: SessionControls,
    val entries: List<ComposerAgentEntry>,
    /** What is known of all the models of the agent. */
    val catalog: AgentCatalog? = null,
    val hostId: String? = null,
    /** What chats ran with, the newest first; only those on [hostId] count. */
    val uses: List<ModelUse> = emptyList(),
    /** The agents whose recent models are offered. */
    val recentOf: Set<String> = emptySet(),
    /** Whether the agent can be asked here what a model can be set to. */
    val canAsk: Boolean = true,
)

/**
 * The picker of one composer. An agent can have hundreds of models, and a composer is drawn again at every letter
 * and every update of the transcript, so its picker is made once for each [PickerSource], and on [compute].
 */
internal class Pickers(private val compute: CoroutineDispatcher, private val make: (PickerSource) -> ModelPickerState = ChatMapping::picker) {
    private var last: Pair<PickerSource, ModelPickerState>? = null

    suspend fun of(source: PickerSource): ModelPickerState =
        last?.takeIf { it.first == source }?.second ?: withContext(compute) { make(source) }.also { last = source to it }
}
