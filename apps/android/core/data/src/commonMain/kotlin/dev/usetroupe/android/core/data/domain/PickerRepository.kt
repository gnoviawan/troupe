package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentOverride
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.ListAcpCatalogPayload
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SetModelPayload
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The store key the stored agent configs live under (`persistence.types.ts:94`). */
const val ACP_AGENTS_STORE_KEY: String = "shared/lww/acp/agents"

/** A composer control write's outcome. */
sealed interface ControlResult {
    data object Ok : ControlResult

    data class Failed(val code: String?, val message: String?) : ControlResult
}

/**
 * The per-chat composer controls: models, modes and every config option (effort, context,
 * thinking level) the agent reported. Seeded by `create_session` / `resume_session` /
 * `load_session` and by `session_created`, then kept current from `models_update`, `mode_update`
 * and `config_options_update` (protocol.md §3.3, §3.5).
 */
data class SessionControls(
    val agentId: AgentId? = null,
    val models: SessionModelState? = null,
    val modes: SessionModeState? = null,
    val configOptions: List<SessionConfigOption> = emptyList(),
) {
    /** The `category: "model"` option when the agent expresses its model that way. */
    val modelOption: SessionConfigOption?
        get() = configOptions.firstOrNull { it.category?.value == "model" }

    /** The `category: "thought_level"` option: the Effort row. */
    val thoughtLevelOption: SessionConfigOption?
        get() = configOptions.firstOrNull { it.category?.value == "thought_level" }

    /** The model rows the picker shows: the legacy `models` view, else the model config option. */
    val modelChoices: List<Pair<String, String>>
        get() = models?.availableModels?.map { it.modelId to it.name }
            ?: modelOption?.flatOptions?.map { it.value to it.name }
            ?: emptyList()

    val currentModelId: String?
        get() = models?.currentModelId ?: modelOption?.currentValue?.asString()

    val currentModeId: String? get() = modes?.currentModeId

    /** Folds one picker event; other events return this unchanged. */
    fun withEvent(event: SessionEvent): SessionControls = when (event) {
        is SessionEvent.SessionCreated -> copy(
            agentId = agentId ?: event.agentId,
            models = event.models ?: models,
            modes = event.modes ?: modes,
            configOptions = event.configOptions ?: configOptions,
        )
        is SessionEvent.ModelsUpdated -> copy(agentId = agentId ?: event.agentId, models = event.models)
        is SessionEvent.ModeUpdated -> copy(
            agentId = agentId ?: event.agentId,
            modes = SessionModeState(
                currentModeId = event.currentModeId,
                availableModes = event.availableModes ?: modes?.availableModes.orEmpty(),
            ),
        )
        is SessionEvent.ConfigOptionsUpdated ->
            copy(agentId = agentId ?: event.agentId, configOptions = event.configOptions)
        else -> this
    }
}

/** A `JsonElement` read as a string, or null when it is not a JSON string. */
internal fun JsonElement.asString(): String? = (this as? JsonPrimitive)?.takeIf { it.isString }?.content

/**
 * The new-chat picker and the per-chat composer controls.
 *
 * The picker has no host list of its own: [entries] is [ComposerProjection] over
 * `store_read shared/lww/acp/agents` (kept live by the `store` watch) and `list_acp_catalog`
 * (protocol.md §3.3). Controls are per chat, never per agent: two chats on one agent keep two
 * model picks.
 */
class PickerRepository(
    private val link: HostLink,
    scope: CoroutineScope,
) {
    private val stored = MutableStateFlow<List<StoredAgentConfig>>(emptyList())
    private val catalog = MutableStateFlow<AcpCatalog?>(null)

    /** Troupe's registry overlay as this host serves it, by agent id; empty until it answers. */
    private val overlay = MutableStateFlow<Map<String, AgentOverride>>(emptyMap())
    private val _entries = MutableStateFlow<List<ComposerAgentEntry>>(emptyList())

    /** Every agent row, in catalog order, then the custom configs the catalog does not name. */
    val entries: StateFlow<List<ComposerAgentEntry>> = _entries.asStateFlow()

    private val _loaded = MutableStateFlow(false)

    /** The host said which agents are stored and which there are. Before that a missing agent is only not here yet. */
    val loaded: StateFlow<Boolean> = _loaded.asStateFlow()

    private val controls = ConcurrentMap<String, MutableStateFlow<SessionControls>>()

    init {
        scope.launch {
            link.watch(WsWatchName.Store, ACP_AGENTS_STORE_KEY)
                .catch { failure ->
                    DataLog.warn("agents store watch ended: ${simpleNameOf(failure)}")
                }
                .collect { update ->
                    if (update is WatchUpdate.Store) {
                        stored.value = StoredAgentList.fromJson(update.state.value).configs
                        reproject()
                    }
                }
        }
        scope.launch { refresh() }
    }

    /** Reloads the stored configs and the host catalog, then reprojects. */
    suspend fun refresh() {
        val store = link.request(WsMethods.StoreRead, StoreReadPayload(ACP_AGENTS_STORE_KEY))
        val storedReply = store.okOrNull()
        if (storedReply != null) {
            stored.value = StoredAgentList.fromJson(storedReply.value).configs
        } else if (store.errOrNull()?.code?.value != "not_found") {
            DataLog.warn("store_read ${ACP_AGENTS_STORE_KEY} failed: ${store.failureLabel()}")
        }
        val reply = link.request(WsMethods.ListAcpCatalog, ListAcpCatalogPayload())
        val catalogReply = reply.okOrNull()
        if (catalogReply != null) {
            catalog.value = catalogReply
        } else {
            DataLog.warn("list_acp_catalog failed: ${reply.failureLabel()}")
        }
        // Logos and brand colours (`agent-overlay.ts` `loadAgentOverlay`). A failure keeps what is shown.
        val overlayReply = link.request(WsMethods.GetAcpAgentOverlay, Empty)
        val presentation = overlayReply.okOrNull()
        if (presentation != null) {
            // The first entry of a repeated id wins (`indexAgentOverlay`).
            overlay.value = presentation.overrides.filter { it.id.isNotEmpty() }.reversed().associateBy { it.id }
        } else {
            DataLog.warn("get_acp_agent_overlay failed: ${overlayReply.failureLabel()}")
        }
        reproject()
        // A host that refuses one of them has said all it will.
        if (store !is WsResult.Failed && reply !is WsResult.Failed) _loaded.value = true
    }

    /** The entry a chat reopens with: its `config:<configId>` namespace, else the sole ready row. */
    fun entryForConfig(configId: String?): ComposerAgentEntry? {
        if (configId == null) return null
        return _entries.value.firstOrNull { it.configId == configId }
            ?: _entries.value.firstOrNull { it.config?.key == configId }
    }

    /** One chat's controls; the returned flow is stable per chat. */
    fun controlsFor(chatId: SessionId): StateFlow<SessionControls> =
        controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }.asStateFlow()

    /** Seeds controls from a `create_session` / reopen reply and from `session_created`. */
    fun seed(
        chatId: SessionId,
        agentId: AgentId,
        models: SessionModelState? = null,
        modes: SessionModeState? = null,
        configOptions: List<SessionConfigOption>? = null,
    ) {
        val flow = controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }
        flow.value = flow.value.copy(
            agentId = flow.value.agentId ?: agentId,
            models = models ?: flow.value.models,
            modes = modes ?: flow.value.modes,
            configOptions = configOptions ?: flow.value.configOptions,
        )
    }

    /**
     * Fills the controls a chat lacks from a history page: the host folds the session's models,
     * modes and config options into it (`session_payload/controls.rs`). A chat the host already
     * runs gets no reopen reply, so this is where its controls come from. A control the chat
     * already holds wins, as it is at least as new as the page (`session-controls.ts`
     * `resolveReopenControls`).
     */
    fun seedFromHistory(chatId: SessionId, agentId: AgentId?, page: MaterializedSessionPayload) {
        if (page.models == null && page.modes == null && page.configOptions.isNullOrEmpty()) return
        val flow = controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }
        val held = flow.value
        flow.value = held.copy(
            agentId = held.agentId ?: agentId,
            models = held.models ?: page.models,
            modes = held.modes ?: page.modes,
            configOptions = held.configOptions.ifEmpty { page.configOptions.orEmpty() },
        )
    }

    /** Applies a live session event (from [TranscriptRepository.liveEvents]) to its chat's controls. */
    fun apply(event: SessionEvent) {
        val chat = when (event) {
            is SessionEvent.SessionCreated -> event.sessionId
            is SessionEvent.ModelsUpdated -> event.sessionId
            is SessionEvent.ModeUpdated -> event.sessionId
            is SessionEvent.ConfigOptionsUpdated -> event.sessionId
            else -> return
        }
        val flow = controls.computeIfAbsent(chat.value) { MutableStateFlow(SessionControls()) }
        flow.value = flow.value.withEvent(event)
    }

    /** `set_model`; the host also emits `models_update`, which stays authoritative. */
    suspend fun setModel(chatId: SessionId, agentId: AgentId, modelId: String): ControlResult {
        val reply = link.request(WsMethods.SetModel, SetModelPayload(agentId, chatId, modelId))
        if (reply.okOrNull() != null) {
            val flow = controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }
            val current = flow.value
            val models = current.models?.let { it.copy(currentModelId = modelId) }
            flow.value = current.copy(models = models)
        }
        return reply.toControlResult()
    }

    /** `set_mode`; the host also emits `mode_update`. */
    suspend fun setMode(chatId: SessionId, agentId: AgentId, modeId: String): ControlResult {
        val reply = link.request(WsMethods.SetMode, SetModePayload(agentId, chatId, modeId))
        if (reply.okOrNull() != null) {
            val flow = controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }
            val current = flow.value
            val modes = current.modes?.let { it.copy(currentModeId = modeId) }
            flow.value = current.copy(modes = modes)
        }
        return reply.toControlResult()
    }

    /**
     * `set_config_option`: [value] is a string for a `select` and a boolean for a `boolean`
     * option. The reply is the whole new option list, so the controls update from it directly.
     */
    suspend fun setConfigOption(
        chatId: SessionId,
        agentId: AgentId,
        configId: String,
        value: JsonPrimitive,
    ): ControlResult {
        val reply = link.request(
            WsMethods.SetConfigOption,
            SetConfigOptionPayload(agentId, chatId, configId, value),
        )
        val options = reply.okOrNull()
        if (options != null) {
            val flow = controls.computeIfAbsent(chatId.value) { MutableStateFlow(SessionControls()) }
            flow.value = flow.value.copy(configOptions = options)
        }
        return reply.toControlResult()
    }

    private fun reproject() {
        val host = catalog.value
        val unavailable = ((host?.host?.runtimes as? JsonObject)?.get("unavailableReason") as? JsonPrimitive)
            ?.takeIf { it.isString }?.content
        val overrides = overlay.value
        _entries.value = ComposerProjection.entries(host, stored.value, unavailable)
            .map { entry -> entry.copy(hostOverride = overrides[entry.templateId]) }
    }

    private fun WsResult<*>.toControlResult(): ControlResult {
        if (okOrNull() != null) return ControlResult.Ok
        val error = errOrNull()
        return ControlResult.Failed(error?.code?.value, error?.message ?: failureText())
    }
}

/** A chat's controls as a flow, for a caller that already holds a [PickerRepository]. */
fun PickerRepository.controls(chatId: SessionId): Flow<SessionControls> = controlsFor(chatId).map { it }
