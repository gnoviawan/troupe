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
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * What each agent offers a new chat, by config id: its models, efforts and modes, set as the agent
 * sets them itself. An agent tells this only to a running session, so the desktop keeps the last
 * answer in the host's store (`stores/acp-store/model-catalog.ts`), and so does this phone. The
 * host gives every device its own copy and refuses it the others' (`web/store/scope.rs`).
 */
class AgentCatalogs(
    private val link: HostLink,
    /** This phone's id on the host, once signed in. */
    private val deviceId: () -> String?,
    private val clock: () -> Long = ::epochMillis,
) {
    private val known = MutableStateFlow<Map<String, SessionControls>>(emptyMap())
    val catalogs: StateFlow<Map<String, SessionControls>> = known.asStateFlow()

    /** The config ids whose catalog in [known] the host has not stored. */
    private val unsaved = MutableStateFlow<Set<String>>(emptySet())

    /** Reads [configId]'s stored catalog, unless this phone has a newer one already. */
    suspend fun load(configId: String) {
        val key = key(configId)?.takeUnless { configId in known.value } ?: return
        val reply = link.request(WsMethods.StoreRead, StoreReadPayload(key))
        val stored = reply.okOrNull()?.value?.let(::decode) ?: return
        known.update { mapOf(configId to stored) + it }
    }

    /** [controls] are what a session of [configId] just started with, before any pick. */
    suspend fun keep(configId: String, controls: SessionControls) {
        val offered = SessionControls(
            models = controls.models,
            modes = controls.modes,
            configOptions = listOfNotNull(controls.modelOption, controls.thoughtLevelOption),
        )
        if (offered == SessionControls() || (known.value[configId] == offered && configId !in unsaved.value)) return
        known.update { it + (configId to offered) }
        unsaved.update { it + configId }
        val key = key(configId) ?: return
        val reply = link.request(WsMethods.StoreWrite, StoreWritePayload(key, encode(offered)))
        if (reply.okOrNull() == null) DataLog.warn("store_write of a model catalog failed: ${reply.failureLabel()}") else unsaved.update { it - configId }
    }

    private fun key(configId: String): String? = deviceId()?.let { "device/$it/agents/model-catalog/$configId" }

    private fun encode(controls: SessionControls): JsonElement = JsonObject(
        mapOf(
            "_version" to JsonPrimitive(1),
            "data" to JSON.encodeToJsonElement(
                Stored.serializer(),
                Stored(controls.models, controls.modelOption?.stored(), controls.modes, controls.thoughtLevelOption?.stored(), clock()),
            ),
        ),
    )

    private fun decode(value: JsonElement): SessionControls? {
        val data = (value as? JsonObject)?.get("data") as? JsonObject ?: return null
        val stored = runCatching { JSON.decodeFromJsonElement(Stored.serializer(), data) }.getOrNull() ?: return null
        return SessionControls(
            models = stored.models,
            modes = stored.modes,
            configOptions = listOfNotNull(stored.modelOption?.option("model"), stored.effortOption?.option("thought_level")),
        ).takeIf { it != SessionControls() }
    }

    /** `PersistedModelCatalog` (`src/shared/types/persistence.types.ts`), and the effort next to it. */
    @Serializable
    private data class Stored(
        val models: SessionModelState? = null,
        val modelOption: StoredOption? = null,
        val modes: SessionModeState? = null,
        val effortOption: StoredOption? = null,
        val updatedAt: Long = 0,
    )

    @Serializable
    private data class StoredOption(val id: String, val name: String, val currentValue: String, val options: List<StoredValue>) {
        fun option(category: String) = SessionConfigOption(
            id = id,
            name = name,
            category = ConfigOptionCategory(category),
            type = SessionConfigOption.TYPE_SELECT,
            currentValue = JsonPrimitive(currentValue),
            options = options.map { ConfigSelectEntry.Option(it.value, it.name, it.description) },
        )
    }

    @Serializable
    private data class StoredValue(val value: String, val name: String, val description: String? = null)

    private fun SessionConfigOption.stored(): StoredOption? = currentValue.asString()?.let { current ->
        StoredOption(id, name, current, flatOptions.map { StoredValue(it.value, it.name, it.description) })
    }

    private companion object {
        val JSON = Json {
            ignoreUnknownKeys = true
            explicitNulls = false
        }
    }
}
