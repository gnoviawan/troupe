package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.ConfigSelectEntry
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.SessionModelState
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.WsMethods
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.updateAndGet
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** What a model can be set to, as a session on it said at [at]; nothing at all is an answer too. */
@Serializable
data class KnownSettings(val options: List<SessionConfigOption>, val at: Long)

/** What an agent offers a new chat. */
data class AgentCatalog(
    /** Its models and modes, set as the agent sets them itself. */
    val controls: SessionControls = SessionControls(),
    /** By model id, for each model a session was on; under [ANY_MODEL] for an agent whose settings do not depend on it. */
    val settings: Map<String, KnownSettings> = emptyMap(),
) {
    /** What [modelId] can be set to; null when no session said. A null [modelId] is an agent without models. */
    fun settingsOf(modelId: String?): KnownSettings? = settings[modelId.orEmpty()] ?: settings[ANY_MODEL]

    /** The names of the efforts of [modelId]; none when no session said. */
    fun effortNames(modelId: String): List<String> = settingsOf(modelId)?.effortNames.orEmpty()

    private val KnownSettings.effortNames: List<String> get() = SessionControls(configOptions = options).effortNames

    /**
     * No model of it has an effort to set. One that has none says nothing of the others, so this holds only
     * once all of them were asked, or when the agent puts the effort in the names of its models.
     */
    val setsEffortItself: Boolean
        get() = settings.isNotEmpty() && settings.values.all { it.effortNames.isEmpty() } &&
            (ANY_MODEL in settings || controls.effortInModel || controls.modelChoices.all { (id) -> (settings[id]?.at ?: 0) > 0 })

    /** Some model of it can be set to something besides an effort. */
    val hasOthers: Boolean
        get() = settings.values.any { known -> known.options.any { it.category != ConfigOptionCategory.ThoughtLevel } }

    /** With what a session that just started, on the agent's own values, says. */
    fun startedWith(started: SessionControls, at: Long): AgentCatalog {
        val controls = started.onItsModelOption()
        val model = if (controls.modelOption == null) ANY_MODEL else controls.currentModelId.orEmpty()
        return AgentCatalog(
            SessionControls(models = controls.models, modes = controls.modes, configOptions = listOfNotNull(controls.modelOption, controls.modeOption)),
            // Its models can have settings of their own now.
            if (model == ANY_MODEL) settings else settings - ANY_MODEL,
        ).learned(model, controls.modelSettings, at)
    }

    fun learned(modelId: String, options: List<SessionConfigOption>, at: Long): AgentCatalog =
        copy(settings = (settings - modelId + (modelId to KnownSettings(options, at))).entries.sortedByDescending { it.value.at }.take(MAX_MODELS).associate { it.key to it.value })

    /**
     * This store entry still does for [now]: it says the same, and its times are less than a day behind. An old
     * chat goes by those times, but a write each time an agent says the same again would be many.
     */
    internal fun serves(now: AgentCatalog): Boolean = controls == now.controls && settings.keys == now.settings.keys &&
        now.settings.all { (model, known) -> settings.getValue(model).let { it.options == known.options && known.at - it.at < DAY_MS } }

    private companion object {
        const val ANY_MODEL = ""

        /** An agent can have hundreds of models, and few of them are ever picked. */
        const val MAX_MODELS = 60

        const val DAY_MS = 24 * 60 * 60_000L
    }
}

/**
 * What each agent offers a new chat, by config id: its models and modes, and what each model can be set
 * to. An agent tells this only to a running session, and the settings only of the model that session is
 * on, so the desktop keeps the last answer in the host's store (`stores/acp-store/model-catalog.ts`),
 * and so does this phone. The host gives every device its own copy and refuses it the others'
 * (`web/store/scope.rs`).
 */
class AgentCatalogs(
    private val link: HostLink,
    /** This phone's id on the host, once signed in. */
    private val deviceId: () -> String?,
    private val clock: () -> Long = ::epochMillis,
) {
    private val known = MutableStateFlow<Map<String, AgentCatalog>>(emptyMap())
    val catalogs: StateFlow<Map<String, AgentCatalog>> = known.asStateFlow()

    /** By config id, the catalog the host surely has stored. */
    private val stored = MutableStateFlow<Map<String, AgentCatalog>>(emptyMap())

    /** By config id, held by the one who writes: an older write that arrived last would stay on the host. */
    private val writes = MutableStateFlow<Map<String, Mutex>>(emptyMap())

    /** The config ids the host answered for, also that it has none. Before that nothing is written: it would replace what is stored. */
    private val read = MutableStateFlow<Set<String>>(emptySet())

    /** Reads [configId]'s stored catalog, unless this phone has it already. */
    suspend fun load(configId: String) {
        val key = key(configId)?.takeUnless { configId in read.value } ?: return
        val reply = link.request(WsMethods.StoreRead, StoreReadPayload(key)).okOrNull() ?: return
        read.update { it + configId }
        val kept = decode(reply.value) ?: return
        stored.update { it + (configId to kept) }
        known.update { all ->
            // A session can have said something meanwhile.
            val newer = all[configId] ?: return@update all + (configId to kept)
            all + (configId to AgentCatalog(newer.controls.takeUnless { it == SessionControls() } ?: kept.controls, kept.settings + newer.settings))
        }
    }

    /** [controls] are what a session of [configId] just started with, before any pick. */
    suspend fun keep(configId: String, controls: SessionControls) {
        if (controls.copy(agentId = null) != SessionControls()) change(configId) { it.startedWith(controls, clock()) }
    }

    /** A session of [configId] just came to [modelId], which can be set to [options]. */
    suspend fun learn(configId: String, modelId: String, options: List<SessionConfigOption>) =
        change(configId) { it.learned(modelId, options, clock()) }

    private suspend fun change(configId: String, change: (AgentCatalog) -> AgentCatalog) {
        load(configId)
        known.update { all -> all + (configId to change(all[configId] ?: AgentCatalog())) }
        writes.updateAndGet { if (configId in it) it else it + (configId to Mutex()) }.getValue(configId).withLock {
            val written = known.value[configId] ?: return
            if (stored.value[configId]?.serves(written) == true) return
            val key = key(configId)?.takeIf { configId in read.value } ?: return
            // One that gets no answer can have arrived all the same.
            stored.update { it - configId }
            val reply = link.request(WsMethods.StoreWrite, StoreWritePayload(key, encode(written)))
            if (reply.okOrNull() == null) {
                DataLog.warn("store_write of a model catalog failed: ${reply.failureLabel()}")
            } else {
                stored.update { it + (configId to written) }
            }
        }
    }

    private fun key(configId: String): String? = deviceId()?.let { "device/$it/agents/model-catalog/$configId" }

    private fun encode(catalog: AgentCatalog): JsonElement = JsonObject(
        mapOf(
            "_version" to JsonPrimitive(1),
            "data" to JSON.encodeToJsonElement(
                Stored.serializer(),
                Stored(
                    models = catalog.controls.models,
                    modelOption = catalog.controls.modelOption?.stored(),
                    modes = catalog.controls.modes,
                    effortOption = catalog.settingsOf(catalog.controls.currentModelId)?.options?.firstOrNull { it.category == ConfigOptionCategory.ThoughtLevel }?.stored(),
                    modeOption = catalog.controls.modeOption?.stored(),
                    settings = catalog.settings,
                    updatedAt = clock(),
                ),
            ),
        ),
    )

    private fun decode(value: JsonElement): AgentCatalog? {
        val data = (value as? JsonObject)?.get("data") as? JsonObject ?: return null
        val stored = runCatching { JSON.decodeFromJsonElement(Stored.serializer(), data) }.getOrNull() ?: return null
        val controls = SessionControls(
            models = stored.models,
            modes = stored.modes,
            configOptions = listOfNotNull(stored.modelOption?.option("model"), stored.modeOption?.option("mode")),
        )
        // An app that did not ask each model kept one effort: that of the model the agent starts on, and only a part of its settings.
        val settings = stored.settings
            ?: stored.effortOption?.let { mapOf(controls.currentModelId.orEmpty() to KnownSettings(listOf(it.option("thought_level")), at = 0)) }.orEmpty()
        return AgentCatalog(controls, settings).takeIf { it != AgentCatalog() }
    }

    /**
     * `PersistedModelCatalog` (`src/shared/types/persistence.types.ts`), and what this phone needs next to it. An
     * older app reads [effortOption] and passes over what it does not know.
     */
    @Serializable
    private data class Stored(
        val models: SessionModelState? = null,
        val modelOption: StoredOption? = null,
        val modes: SessionModeState? = null,
        val effortOption: StoredOption? = null,
        val modeOption: StoredOption? = null,
        val settings: Map<String, KnownSettings>? = null,
        val updatedAt: Long = 0,
    )

    @Serializable
    private data class StoredOption(val id: String, val name: String, val currentValue: String, val options: List<StoredValue>) {
        fun option(category: String): SessionConfigOption = SessionConfigOption(
            id = id,
            name = name,
            category = ConfigOptionCategory(category),
            type = SessionConfigOption.TYPE_SELECT,
            currentValue = JsonPrimitive(currentValue),
            options = options.groupBy { it.group }.flatMap { (group, values) ->
                val offered = values.map { ConfigSelectEntry.Option(it.value, it.name, it.description) }
                if (group == null) offered else listOf(ConfigSelectEntry.Group(group, group, offered))
            },
        )
    }

    @Serializable
    private data class StoredValue(val value: String, val name: String, val description: String? = null, val group: String? = null)

    private fun SessionConfigOption.stored(): StoredOption? = currentValue.asString()?.let { current ->
        StoredOption(
            id,
            name,
            current,
            options.orEmpty().flatMap { entry ->
                when (entry) {
                    is ConfigSelectEntry.Option -> listOf(StoredValue(entry.value, entry.name, entry.description))
                    is ConfigSelectEntry.Group -> entry.options.map { StoredValue(it.value, it.name, it.description, entry.name) }
                }
            },
        )
    }

    private companion object {
        val JSON = Json {
            ignoreUnknownKeys = true
            explicitNulls = false
        }
    }
}
