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
import dev.usetroupe.android.core.model.SessionReopenOutcome
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.SetModePayload
import dev.usetroupe.android.core.model.SetModelPayload
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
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

    private val controls = ConcurrentMap<String, Held>()

    /** One chat's controls, and what of them a screen shows. */
    private class Held {
        private val state = MutableStateFlow(ChatControls())
        private val view = MutableStateFlow(SessionControls())
        val shown: StateFlow<SessionControls> = view.asStateFlow()
        val value: ChatControls get() = state.value

        fun update(change: (ChatControls) -> ChatControls) {
            state.update(change)
            // Again when somebody else changed it meanwhile, so the newest one shows last.
            do {
                val now = state.value
                view.value = now.shown
            } while (state.value !== now)
        }
    }

    private fun held(chatId: SessionId): Held = controls.computeIfAbsent(chatId.value) { Held() }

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

    /** One chat's controls, with the picks that wait for its agent; the returned flow is stable per chat. */
    fun controlsFor(chatId: SessionId): StateFlow<SessionControls> = held(chatId).shown

    /** Seeds controls from a `create_session` / reopen reply and from `session_created`. */
    fun seed(
        chatId: SessionId,
        agentId: AgentId,
        models: SessionModelState? = null,
        modes: SessionModeState? = null,
        configOptions: List<SessionConfigOption>? = null,
    ) = held(chatId).update { it.copy(reported = it.reported.reportedBy(agentId, models, modes, configOptions)) }

    private fun SessionControls.reportedBy(
        agent: AgentId?,
        models: SessionModelState?,
        modes: SessionModeState?,
        configOptions: List<SessionConfigOption>?,
    ) = SessionControls(agentId ?: agent, models ?: this.models, modes ?: this.modes, configOptions ?: this.configOptions)

    /**
     * Fills the controls a chat lacks from a history page: the host folds the session's models,
     * modes and config options into it (`session_payload/controls.rs`). A chat the host already
     * runs gets no reopen reply, so this is where its controls come from. A control the chat
     * already holds wins, as it is at least as new as the page (`session-controls.ts`
     * `resolveReopenControls`), unless the page has a change that this phone never got.
     */
    fun seedFromHistory(chatId: SessionId, agentId: AgentId?, page: MaterializedSessionPayload) {
        if (!page.hasControls) return
        held(chatId).update { held ->
            val had = held.reported
            val pageSeq = page.controlsSeq
            if (held.seq != null && pageSeq != null && pageSeq > held.seq) {
                held.copy(reported = had.reportedBy(agentId, page.models, page.modes, page.offeredOptions), seq = pageSeq)
            } else {
                held.copy(
                    reported = SessionControls(
                        agentId = had.agentId ?: agentId,
                        models = had.models ?: page.models,
                        modes = had.modes ?: page.modes,
                        configOptions = had.configOptions.ifEmpty { page.offeredOptions.orEmpty() },
                    ),
                )
            }
        }
    }

    private val MaterializedSessionPayload.hasControls: Boolean get() = models != null || modes != null || offeredOptions != null

    private val MaterializedSessionPayload.offeredOptions: List<SessionConfigOption>? get() = configOptions?.ifEmpty { null }

    /** Applies a live session event (from [TranscriptRepository.liveEvents]) to its chat's controls. */
    fun apply(event: SessionEvent, seq: Long? = null) {
        val chat = when (event) {
            is SessionEvent.SessionCreated -> event.sessionId
            is SessionEvent.ModelsUpdated -> event.sessionId
            is SessionEvent.ModeUpdated -> event.sessionId
            is SessionEvent.ConfigOptionsUpdated -> event.sessionId
            else -> return
        }
        held(chat).update { it.copy(reported = it.reported.withEvent(event), seq = seq?.takeIf { at -> at > 0 } ?: it.seq) }
    }

    /** The reader picked [pick]: it shows at once, and waits until the agent has it ([PickSettler]). */
    internal fun pick(chatId: SessionId, pick: ControlPick) = held(chatId).update { it.wanting(PendingPick(pick, own = true)) }

    /** [pick] is what the reader sees, without having picked it. */
    internal fun show(chatId: SessionId, pick: ControlPick) = held(chatId).update { it.wanting(PendingPick(pick, own = false)) }

    /** What the agent of [chatId] does not have yet, in the order to set it. */
    internal fun pending(chatId: SessionId): List<PendingPick> = controls[chatId.value]?.value?.pending.orEmpty()

    fun hasPending(chatId: SessionId): Boolean = pending(chatId).isNotEmpty()

    /** What the agent of [chatId] said it runs on. */
    internal fun reported(chatId: SessionId): SessionControls = held(chatId).value.reported

    /** The agent has [next], or never will. A newer pick in its place stays. */
    internal fun settled(chatId: SessionId, next: PendingPick) = drop(chatId) { it === next }

    internal fun dropShownOptions(chatId: SessionId) = drop(chatId) { !it.own && it.pick is ControlPick.Option }

    private fun drop(chatId: SessionId, which: (PendingPick) -> Boolean) =
        held(chatId).update { it.copy(pending = it.pending.filterNot(which)) }

    /**
     * An agent starts for [chatId], and may start it on its defaults. What the chat had until now
     * has to be put back. The computer says what that is, in [page], as another device can have
     * changed it; without a page it is what this phone has. The reader's own picks go on top.
     */
    internal fun reopening(chatId: SessionId, page: MaterializedSessionPayload?) = held(chatId).update { held ->
        val had = if (page == null) held.reported else held.reported.reportedBy(null, page.models, page.modes, page.offeredOptions)
        val shown = had.picks().map { PendingPick(it, own = false) }
        (shown + held.pending.filter { it.own }).fold(ChatControls(had, seq = held.seq), ChatControls::wanting)
    }

    /** The agent has [chatId] again and [outcome] says on what. What it does not mention may be anything. */
    internal fun reopened(chatId: SessionId, agentId: AgentId, outcome: SessionReopenOutcome) = held(chatId).update { held ->
        val options = outcome.configOptions
        held.copy(
            reported = held.reported.reportedBy(agentId, outcome.models, outcome.modes, options),
            pending = held.pending.map {
                val unreported = when (it.pick) {
                    is ControlPick.Model -> outcome.models == null && options == null
                    is ControlPick.Mode -> outcome.modes == null
                    is ControlPick.Option -> options == null
                }
                if (unreported) PendingPick(it.pick, it.own, unreported = true) else it
            },
        )
    }

    /** The start is over. If it failed, what was to be put back is in the chat's history. */
    internal fun reopenEnded(chatId: SessionId) = drop(chatId) { !it.own }

    /**
     * `set_model`, `set_mode` or `set_config_option`. The host also emits the change as an event, which
     * stays authoritative: when it came first and says otherwise, it stands. An option's reply is the
     * whole new list, or nothing when the agent sent none, which this app cannot decode.
     */
    internal suspend fun set(chatId: SessionId, agentId: AgentId, pick: ControlPick): ControlResult {
        val before = reported(chatId).valueFor(pick)
        var listed = false
        val reply: WsResult<*> = when (pick) {
            is ControlPick.Model -> link.request(WsMethods.SetModel, SetModelPayload(agentId, chatId, pick.id))
            is ControlPick.Mode -> link.request(WsMethods.SetMode, SetModePayload(agentId, chatId, pick.id))
            is ControlPick.Option -> link.request(WsMethods.SetConfigOption, SetConfigOptionPayload(agentId, chatId, pick.id, pick.value)).also { options ->
                options.okOrNull()?.let { list ->
                    listed = true
                    held(chatId).update { it.copy(reported = it.reported.copy(configOptions = list)) }
                }
            }
        }
        val withoutList = pick is ControlPick.Option && reply.requestFailureOrNull() == RequestFailure.Malformed
        if (reply.okOrNull() == null && !withoutList) {
            return ControlResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        }
        if (!listed) held(chatId).update { if (it.reported.valueFor(pick) == before) it.copy(reported = it.reported.with(pick)) else it }
        return ControlResult.Ok
    }

    private fun reproject() {
        val host = catalog.value
        val unavailable = ((host?.host?.runtimes as? JsonObject)?.get("unavailableReason") as? JsonPrimitive)
            ?.takeIf { it.isString }?.content
        val overrides = overlay.value
        _entries.value = ComposerProjection.entries(host, stored.value, unavailable)
            .map { entry -> entry.copy(hostOverride = overrides[entry.templateId]) }
    }
}

/** A chat's controls as a flow, for a caller that already holds a [PickerRepository]. */
fun PickerRepository.controls(chatId: SessionId): Flow<SessionControls> = controlsFor(chatId).map { it }
