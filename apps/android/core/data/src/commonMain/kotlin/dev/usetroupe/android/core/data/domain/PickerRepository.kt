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
import dev.usetroupe.android.core.model.SessionModel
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
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** The store key the stored agent configs live under (`persistence.types.ts:94`). */
const val ACP_AGENTS_STORE_KEY: String = "shared/lww/acp/agents"

/** A composer control write's outcome. */
sealed interface ControlResult {
    data object Ok : ControlResult

    /** The agent has the pick, but nobody answered for a setting that came with it: the chat can show another one than the reader likes. */
    data object SettingUnanswered : ControlResult

    data class Failed(val code: String?, val message: String?) : ControlResult

    companion object {
        /** The code of a [Failed] write that nobody answered. */
        const val NO_REPLY: String = "timeout"
    }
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
    /** Nobody said yet what this model can be set to: another one was picked, or the chat's history does not tell. The settings of the one before are not here. */
    val settingsUnknown: Boolean = false,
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

    /** Also that of an agent that has its mode only as an option. */
    val currentModeId: String? get() = modeState?.currentModeId

    /** Folds one picker event; other events return this unchanged. */
    fun withEvent(event: SessionEvent): SessionControls = when (event) {
        is SessionEvent.SessionCreated -> copy(
            agentId = agentId ?: event.agentId,
            models = event.models ?: models,
            modes = event.modes ?: modes,
            configOptions = event.configOptions ?: configOptions,
            settingsUnknown = leavesUnknown(event.models, event.configOptions),
        ).onItsModelOption()
        is SessionEvent.ModelsUpdated -> copy(agentId = agentId ?: event.agentId, models = event.models, settingsUnknown = false)
        is SessionEvent.ModeUpdated -> copy(
            agentId = agentId ?: event.agentId,
            modes = SessionModeState(
                currentModeId = event.currentModeId,
                availableModes = event.availableModes ?: modes?.availableModes.orEmpty(),
            ),
        )
        is SessionEvent.ConfigOptionsUpdated ->
            copy(agentId = agentId ?: event.agentId, configOptions = event.configOptions, settingsUnknown = false).onItsModelOption()
        else -> this
    }

    /** Whether a log that names [models] and [options] still leaves open what the model can be set to: an old one, or that of an old agent, has no options. */
    internal fun leavesUnknown(models: SessionModelState?, options: List<SessionConfigOption>?): Boolean =
        options == null && (settingsUnknown || this.models == null && configOptions.isEmpty() && models != null)

    /**
     * An agent with a model option says there which model runs. The host sends [models] along in replies
     * and pages, but a change only as the new option list (`session_payload/controls.rs`).
     */
    internal fun onItsModelOption(): SessionControls {
        val option = modelOption ?: return this
        val current = option.currentValue.asString() ?: return this
        if (models == null || models.currentModelId == current) return this
        val offered = option.flatOptions.map { SessionModel(it.value, it.name, it.description) }
        return copy(models = SessionModelState(current, offered.ifEmpty { models.availableModels }))
    }
}

private val NO_LIST = setOf("not_found", "not_implemented")

/**
 * Whether this list did not come. A connection that went away says so itself, and a computer without a stored
 * list, or too old to have one, has said all it will.
 */
private val WsResult<*>.unread: Boolean
    get() = okOrNull() == null && errOrNull()?.code?.value !in NO_LIST &&
        requestFailureOrNull().let { it != RequestFailure.Closed && it != RequestFailure.NotConnected }

/** The chat whose controls [event] changes; null when it changes none. */
private fun controlsChat(event: SessionEvent): SessionId? = when (event) {
    is SessionEvent.SessionCreated -> event.sessionId
    is SessionEvent.ModelsUpdated -> event.sessionId
    is SessionEvent.ModeUpdated -> event.sessionId
    is SessionEvent.ConfigOptionsUpdated -> event.sessionId
    else -> null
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
    /** The agent of a chat said what a model can be set to that it was just put on ([AgentCatalogs.learn]). */
    private val onModelSettings: (chatId: SessionId, modelId: String, options: List<SessionConfigOption>) -> Unit = { _, _, _ -> },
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

    private val _unread = MutableStateFlow(false)

    /** The last [refresh] that ended did not get one of the two lists, though the connection held. */
    val unread: StateFlow<Boolean> = _unread.asStateFlow()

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
        _unread.value = store.unread || reply.unread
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
    ) = held(chatId).update { it.copy(reported = it.reported.reportedBy(agentId, models, modes, configOptions), resting = null) }

    private fun SessionControls.reportedBy(
        agent: AgentId?,
        models: SessionModelState?,
        modes: SessionModeState?,
        configOptions: List<SessionConfigOption>?,
    ) = SessionControls(agentId ?: agent, models ?: this.models, modes ?: this.modes, configOptions ?: this.configOptions).onItsModelOption()

    /** What the history [page] says goes over these. It is not the agent that speaks, so what nobody said stays unknown. */
    private fun SessionControls.withPage(agent: AgentId?, page: MaterializedSessionPayload) =
        reportedBy(agent, page.models, page.modes, page.offeredOptions).copy(settingsUnknown = settingsUnknown && page.configOptions == null)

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
                held.copy(reported = had.withPage(agentId, page), seq = pageSeq, resting = held.resting.takeIf { page.configOptions == null })
            } else {
                held.copy(
                    reported = SessionControls(
                        agentId = had.agentId ?: agentId,
                        models = had.models ?: page.models,
                        modes = had.modes ?: page.modes,
                        configOptions = had.configOptions.ifEmpty { page.offeredOptions.orEmpty() },
                        settingsUnknown = had.leavesUnknown(page.models, page.configOptions),
                    ).onItsModelOption(),
                    // So that the next page knows whether it is newer.
                    seq = held.seq ?: pageSeq,
                )
            }
        }
    }

    private val MaterializedSessionPayload.hasControls: Boolean get() = models != null || modes != null || offeredOptions != null

    private val MaterializedSessionPayload.offeredOptions: List<SessionConfigOption>? get() = configOptions?.ifEmpty { null }

    /** Applies a live session event (from [TranscriptRepository.liveEvents]) to its chat's controls. */
    fun apply(event: SessionEvent, seq: Long? = null) {
        val chat = controlsChat(event) ?: return
        val had = reported(chat)
        val silent = event is SessionEvent.ModeUpdated || event is SessionEvent.SessionCreated && event.configOptions == null
        held(chat).update { it.copy(reported = it.reported.withEvent(event), seq = seq?.takeIf { at -> at > 0 } ?: it.seq, resting = it.resting.takeIf { silent }) }
        val now = reported(chat)
        val model = now.currentModelId ?: return
        // Another value in the same list is only what somebody picked.
        fun SessionControls.lists() = modelSettings.map { it.copy(currentValue = JsonNull) }
        val news = model != had.currentModelId || now.lists() != had.lists()
        if (event is SessionEvent.ConfigOptionsUpdated && news && now.modelOption != null && had.configOptions.isNotEmpty()) {
            onModelSettings(chat, model, now.modelSettings)
        }
    }

    /**
     * The host started [chatId]'s log over with [events] ([TranscriptRepository]). They are the end of
     * the log, so a control they do not name may have changed too: the next history page wins, also one
     * that is no newer than they are.
     */
    internal fun restarted(chatId: SessionId, events: List<Pair<Long, SessionEvent>>) {
        val changes = events.filter { (_, event) -> controlsChat(event) == chatId }
        held(chatId).update { held ->
            held.copy(reported = changes.fold(held.reported) { controls, (_, event) -> controls.withEvent(event) }, seq = 0L)
        }
    }

    /** The reader picked [pick]: it shows at once, and waits until the agent has it ([PickSettler]). */
    internal fun pick(chatId: SessionId, pick: ControlPick) = held(chatId).update { it.wanting(PendingPick(pick, own = true)) }

    /** A setting that goes with the model the reader just picked. That model may not have it any more. */
    internal fun pickAlong(chatId: SessionId, pick: ControlPick.Option) =
        held(chatId).update { it.wanting(PendingPick(pick, own = true, optional = true)) }

    /** What [modelId] can be set to, for as long as [chatId] waits to run on it. An answer can come after the reader went on to another one. */
    fun offer(chatId: SessionId, modelId: String, options: List<SessionConfigOption>) = held(chatId).update { it.copy(offered = it.offered + (modelId to options)) }

    /** What the model [chatId] rests on can be set to, as far as the phone knows. It shows when the chat's history says nothing of it. */
    internal fun rests(chatId: SessionId, modelId: String, options: List<SessionConfigOption>) = held(chatId).update { it.copy(resting = modelId to options) }

    /** [pick] is what the reader sees, without having picked it. */
    internal fun show(chatId: SessionId, pick: ControlPick) = held(chatId).update { it.wanting(PendingPick(pick, own = false)) }

    /** What the agent of [chatId] does not have yet, in the order to set it. */
    internal fun pending(chatId: SessionId): List<PendingPick> = controls[chatId.value]?.value?.pending.orEmpty()

    fun hasPending(chatId: SessionId): Boolean = pending(chatId).isNotEmpty()

    /** What the agent of [chatId] said it runs on. */
    internal fun reported(chatId: SessionId): SessionControls = held(chatId).value.reported

    /** The agent has [next], or never will. A newer pick in its place stays. */
    internal fun settled(chatId: SessionId, next: PendingPick) = drop(chatId) { it === next }

    /** [ChatControls.settingsOfPick] wait for the agent too. */
    internal fun addSettingsOfPick(chatId: SessionId) = held(chatId).update { it.settingsOfPick().fold(it, ChatControls::with) }

    /** The agent refused [model]: its settings are not for the one that runs on. When another one was picked meanwhile, they are of that. */
    internal fun dropSettingsOf(chatId: SessionId, model: PendingPick) = held(chatId).update { held ->
        if (held.pending.none { it === model }) held else held.copy(pending = held.pending.filterNot { it.pick is ControlPick.Option && !it.setBefore })
    }

    internal fun dropShownOptions(chatId: SessionId) = drop(chatId) { !it.own && it.pick is ControlPick.Option }

    private fun drop(chatId: SessionId, which: (PendingPick) -> Boolean) =
        held(chatId).update { it.copy(pending = it.pending.filterNot(which)) }

    /**
     * An agent starts for [chatId], and may start it on its defaults. What the chat had until now
     * has to be put back. The computer says what that is, in [page], as another device can have
     * changed it; without a page it is what this phone has. The reader's own picks go on top. [seen] is
     * the mode the chat showed when the reader sent: one that asks less is [PendingPick.unseen]. Of what only the
     * phone knew ([ChatControls.resting]) the level is set, which the chip shows. The rest can be from another chat.
     */
    internal fun reopening(chatId: SessionId, page: MaterializedSessionPayload?, seen: String?, configId: String?) = held(chatId).update { held ->
        val had = if (page == null) held.reported else held.reported.withPage(null, page)
        val now = ChatControls(had, seq = page?.controlsSeq ?: held.seq, offered = held.offered, resting = held.resting)
        // The settings of another model are not those of the one the reader picked since.
        val changesModel = held.pending.any { it.own && it.pick is ControlPick.Model && !had.runs(it.pick) }
        val level = now.known.thoughtLevelOption?.id
        fun isSet(option: ControlPick.Option) = !changesModel && (option.id == level || had.configOptions.any { it.id == option.id })
        val shown = now.known.picks().filter { it !is ControlPick.Option || isSet(it) }.map {
            PendingPick(it, own = false, unseen = it is ControlPick.Mode && seen != null && goesPast(configId, it.id, shown = seen))
        }
        (shown + held.pending.filter { it.own } + held.settingsOfPick()).fold(now, ChatControls::with)
    }

    /** Whether [chatId] is about to go on in a mode the reader did not see. */
    internal fun hasUnseenMode(chatId: SessionId): Boolean = pending(chatId).any { it.unseen }

    /** The agent has [chatId] again and [outcome] says on what. What it does not mention may be anything. */
    internal fun reopened(chatId: SessionId, agentId: AgentId, outcome: SessionReopenOutcome) = held(chatId).update { held ->
        val options = outcome.configOptions
        held.copy(
            reported = held.reported.reportedBy(agentId, outcome.models, outcome.modes, options),
            resting = held.resting.takeIf { options == null },
            pending = held.pending.map {
                val unreported = when (it.pick) {
                    is ControlPick.Model -> outcome.models == null && options == null
                    is ControlPick.Mode -> outcome.modes == null && options?.none { option -> option.isMode } != false
                    is ControlPick.Option -> options == null
                }
                if (unreported) it.copy(unreported = true) else it
            },
        )
    }

    /** The start is over. If it failed, what was to be put back is in the chat's history. */
    internal fun reopenEnded(chatId: SessionId) = drop(chatId) { !it.own }

    /**
     * `set_model`, `set_mode` or `set_config_option`. The host also emits the change as an event, which
     * stays authoritative: when it came first and says otherwise, it stands. For a mode that is so also
     * when it names the one before, as an agent can take a mode and stay in its own. An option's reply is
     * the whole new list, or nothing when the agent sent none, which this app cannot decode.
     */
    internal suspend fun set(chatId: SessionId, agentId: AgentId, pick: ControlPick): ControlResult {
        val had = reported(chatId)
        val modeOption = had.modeOption
        var listed = false
        suspend fun option(id: String, value: JsonPrimitive) = link.request(WsMethods.SetConfigOption, SetConfigOptionPayload(agentId, chatId, id, value)).also { options ->
            options.okOrNull()?.let { list ->
                listed = true
                held(chatId).update { it.copy(reported = it.reported.copy(configOptions = list).onItsModelOption()) }
            }
        }
        val reply: WsResult<*> = when {
            pick is ControlPick.Model -> link.request(WsMethods.SetModel, SetModelPayload(agentId, chatId, pick.id))
            pick is ControlPick.Option -> option(pick.id, pick.value)
            pick is ControlPick.Mode && modeOption != null -> option(modeOption.id, JsonPrimitive(pick.id))
            else -> link.request(WsMethods.SetMode, SetModePayload(agentId, chatId, (pick as ControlPick.Mode).id))
        }
        val withoutList = (pick is ControlPick.Option || modeOption != null && pick is ControlPick.Mode) && reply.requestFailureOrNull() == RequestFailure.Malformed
        if (reply.okOrNull() == null && !withoutList) {
            val silent = reply.requestFailureOrNull() == RequestFailure.Timeout
            return ControlResult.Failed(if (silent) ControlResult.NO_REPLY else reply.errOrNull()?.code?.value, reply.failureText())
        }
        if (!listed) {
            held(chatId).update { held ->
                // An event brings a new object, whatever it says.
                val told = if (pick is ControlPick.Mode && modeOption == null) held.reported.modes !== had.modes else held.reported.valueFor(pick) != had.valueFor(pick)
                if (told) held else held.copy(reported = held.reported.with(pick))
            }
        }
        // The event can also come after the reply. The host logs it before, so a page has it.
        val decidesMore = pick is ControlPick.Mode || (pick is ControlPick.Model && (had.modelOption != null || pending(chatId).any { it.pick is ControlPick.Option }))
        if (decidesMore && !listed) link.pageTail(chatId, limit = 1)?.let { recorded(chatId, pick, it) }
        return ControlResult.Ok
    }

    /** What the host logged for [pick] in [page], when that is newer than what this phone has: the mode the agent is in, or the options of the new model. */
    private fun recorded(chatId: SessionId, pick: ControlPick, page: MaterializedSessionPayload) {
        held(chatId).update { it.after(pick, page) }
        val now = reported(chatId)
        if (pick is ControlPick.Model && page.offeredOptions != null && now.configOptions === page.offeredOptions) onModelSettings(chatId, pick.id, now.modelSettings)
    }

    private fun ChatControls.after(pick: ControlPick, page: MaterializedSessionPayload): ChatControls {
        val held = this
        val at = page.controlsSeq
        val modes = page.modes
        val options = page.offeredOptions
        return when {
            at == null || at <= (held.seq ?: 0L) -> held
            pick is ControlPick.Mode && modes != null -> held.copy(
                reported = held.reported.copy(modes = modes.copy(availableModes = modes.availableModes.ifEmpty { held.reported.modes?.availableModes.orEmpty() })),
            )
            pick is ControlPick.Model && options != null -> {
                val listed = held.reported.copy(configOptions = options)
                if (listed.modelOption?.currentValue?.asString() == pick.id) held.copy(reported = listed.onItsModelOption()) else held
            }
            else -> held
        }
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
