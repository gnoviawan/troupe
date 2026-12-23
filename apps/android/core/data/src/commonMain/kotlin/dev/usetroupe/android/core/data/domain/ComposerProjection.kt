package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AcpCatalog
import dev.usetroupe.android.core.model.AgentConfig
import dev.usetroupe.android.core.model.AgentOverride
import dev.usetroupe.android.core.model.CatalogAgent
import dev.usetroupe.android.core.model.CatalogAgentStatus
import dev.usetroupe.android.core.model.InstalledCatalogInfo
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.intOrNull

/**
 * One element of the stored agent list, `shared/lww/acp/agents`
 * (`{_version: 1, data: [StoredAgentConfig]}`, `persistence.types.ts:165-180`), read the way the
 * Rune selector reads it (`apps/rune/crates/model/src/selector/tabs.rs:40-130`). [raw] keeps
 * every field so a save round-trips what this client did not model.
 */
data class StoredAgentConfig(
    val id: String,
    val configId: String? = null,
    val name: String,
    val templateId: String? = null,
    val command: String = "",
    val args: List<String> = emptyList(),
    val env: Map<String, String> = emptyMap(),
    val allowTerminal: Boolean = false,
    val icon: String? = null,
    val raw: JsonObject = JsonObject(emptyMap()),
) {
    /** The id the host keys a spawn on: `configId` when set, else [id] (`entries.rs:20-25`). */
    val key: String get() = configId?.takeIf { it.isNotBlank() } ?: id

    /** The six fields `spawn_agent` takes (`config.rs:76-98`); empty fields fail the host's validation. */
    fun toAgentConfig(): AgentConfig = AgentConfig(
        configId = key,
        name = name,
        command = command,
        args = args,
        env = env,
        allowTerminal = allowTerminal,
    )

    /** True when a spawn with this config would be accepted (`invalid_agent_config` otherwise). */
    val spawnable: Boolean
        get() = key.isNotBlank() && name.isNotBlank() && command.isNotBlank()

    companion object {
        fun fromJson(element: JsonElement): StoredAgentConfig? {
            val obj = element as? JsonObject ?: return null
            val id = obj.str("id")?.takeIf { it.isNotBlank() } ?: return null
            return StoredAgentConfig(
                id = id,
                configId = obj.str("configId")?.takeIf { it.isNotBlank() },
                name = obj.str("name") ?: id,
                templateId = obj.str("templateId")?.takeIf { it.isNotBlank() },
                command = obj.str("command").orEmpty(),
                args = obj.strList("args"),
                env = obj.strMap("env"),
                allowTerminal = obj.boolean("allowTerminal") ?: false,
                icon = obj.str("icon"),
                raw = obj,
            )
        }
    }
}

/** The parsed value of the `shared/lww/acp/agents` store key. */
data class StoredAgentList(val version: Int, val configs: List<StoredAgentConfig>) {
    companion object {
        /**
         * Parses `{_version, data: [...]}`; a plain array and a single object are tolerated
         * because the key has been written by more than one client generation. A malformed
         * entry is skipped, never fatal: one bad config must not empty the picker.
         */
        fun fromJson(element: JsonElement?): StoredAgentList {
            val value = element ?: return StoredAgentList(0, emptyList())
            val obj = value as? JsonObject
            val rawData = obj?.get("data")
            val data: JsonArray = when {
                value is JsonArray -> value
                rawData is JsonArray -> rawData
                else -> return StoredAgentList(obj?.int("_version") ?: 0, emptyList())
            }
            return StoredAgentList(
                version = obj?.int("_version") ?: 1,
                configs = data.mapNotNull(StoredAgentConfig::fromJson),
            )
        }
    }
}

/** How ready a picker row is (`SupportedAcpAgentStatus`, `selector-model.ts`). */
enum class AgentStatus { Ready, InstallRequired, NeedsRuntime, ManualInstall, Unavailable }

/** One agent the new-chat picker can show (`SupportedEntry` in `entries.rs`). */
data class ComposerAgentEntry(
    /** The catalog agent id (`claude-acp`), or the custom config's id. */
    val id: String,
    /** The config id a spawn names (`acp-registry:claude-acp`, or a custom id). */
    val configId: String,
    val name: String,
    val version: String = "",
    val description: String = "",
    val config: StoredAgentConfig? = null,
    val status: AgentStatus = AgentStatus.Unavailable,
    val installable: Boolean = false,
    val unavailableReason: String? = null,
    val installedVersion: String? = null,
    val runtimeLauncher: String? = null,
    /** The host overlay's entry for [templateId] (`get_acp_agent_overlay`): logo, brand colour. */
    val hostOverride: AgentOverride? = null,
    /** The user saved a config for it (`shared/lww/acp/agents`); a host-derived launch command is not one. */
    val stored: Boolean = false,
) {
    val ready: Boolean get() = status == AgentStatus.Ready && config?.spawnable == true

    /** The registry id a logo is keyed by (`EntryGlyph`: `config.templateId ?? templateId`). */
    val templateId: String get() = config?.templateId?.takeIf { it.isNotBlank() } ?: id
}

/** `acp-registry:<agentId>`: how a catalog agent maps to a stored config id (`aliases.rs:23-26`). */
const val REGISTRY_PREFIX: String = "acp-registry:"

fun registryConfigId(agentId: String): String = REGISTRY_PREFIX + agentId

/**
 * The picker projection: the host catalog joined with the user's stored configs.
 *
 * There is no host request that returns "agents the user can pick" (protocol.md §3.3). Rune
 * computes it from the catalog plus `shared/lww/acp/agents`; this is a port of
 * `resolve_catalog_entries` (`apps/rune/crates/model/src/selector/entries.rs:11-205`), with two
 * deliberate limits:
 * - **No legacy alias table.** Rune folds `src/shared/acp-agent-aliases.json` into the match; that
 *   file is shared with the React client and is not part of this module's source set, so a legacy
 *   id and its canonical id stay two rows here. The host resolves the spawn either way.
 * - **No managed-npm policy.** Rune only reads a binary target's `env` for agents outside its
 *   managed npm table; this port always reads it when the install carries no env of its own.
 *   The effect is an extra env entry, never a missing one.
 */
object ComposerProjection {
    /** Rows in catalog order, then custom stored configs the catalog does not name. */
    fun entries(
        catalog: AcpCatalog?,
        stored: List<StoredAgentConfig>,
        hostUnavailableReason: String? = null,
    ): List<ComposerAgentEntry> {
        val persistedByKey = LinkedHashMap<String, StoredAgentConfig>()
        for (config in stored) {
            if (config.id.isEmpty()) continue
            val key = config.key
            val existing = persistedByKey[key]
            if (existing == null) {
                persistedByKey[key] = config
            } else if (!existing.id.startsWith(REGISTRY_PREFIX) && config.id.startsWith(REGISTRY_PREFIX)) {
                // A hand-written custom config wins over the generated registry one.
                persistedByKey[key] = config
            }
        }

        val out = ArrayList<ComposerAgentEntry>()
        val seen = HashSet<String>()
        val platform = catalog?.let { platformArch(it) }
        for (agent in catalog?.agents.orEmpty()) {
            val registryId = registryConfigId(agent.id)
            val persisted = persistedByKey[registryId]
            val configId = persisted?.id?.takeIf { it.startsWith(REGISTRY_PREFIX) } ?: registryId
            seen.add(configId)
            seen.add(registryId)
            persisted?.let {
                seen.add(it.id)
                it.configId?.let(seen::add)
            }
            if (persisted != null) {
                val config = if (persisted.id.startsWith(REGISTRY_PREFIX)) {
                    persisted.copy(name = agent.name, templateId = agent.id)
                } else {
                    persisted
                }
                out.add(
                    ComposerAgentEntry(
                        id = agent.id,
                        configId = configId,
                        name = agent.name,
                        version = agent.version,
                        description = agent.description,
                        config = config,
                        status = AgentStatus.Ready,
                        installedVersion = agent.installed?.version,
                        stored = true,
                    ),
                )
                continue
            }
            val status = statusOf(agent.status)
            val launcher = runtimeLauncher(agent)
            out.add(
                ComposerAgentEntry(
                    id = agent.id,
                    configId = registryId,
                    name = agent.name,
                    version = agent.version,
                    description = agent.description,
                    config = if (status == AgentStatus.Ready) deriveHostConfig(agent, platform) else null,
                    status = status,
                    installable = status == AgentStatus.InstallRequired,
                    unavailableReason = hostUnavailableReason ?: reasonFor(status, agent.name, launcher),
                    installedVersion = agent.installed?.version,
                    runtimeLauncher = launcher,
                ),
            )
        }

        for (config in stored) {
            if (config.id.isEmpty() || config.id.startsWith(REGISTRY_PREFIX)) continue
            if (!seen.add(config.key)) continue
            out.add(
                ComposerAgentEntry(
                    id = config.id,
                    configId = config.key,
                    name = config.name,
                    config = config,
                    status = AgentStatus.Ready,
                    stored = true,
                ),
            )
        }
        return out
    }

    /**
     * The launch command the host would run, for an agent the catalog marks ready but has not
     * installed: the installed binary, else the npx/uvx package (`entries.rs:222-330`).
     */
    fun deriveHostConfig(
        agent: CatalogAgent,
        platform: String? = null,
        installed: InstalledCatalogInfo? = agent.installed,
    ): StoredAgentConfig? {
        val registryId = registryConfigId(agent.id)
        if (installed != null && installed.command.isNotBlank()) {
            // `:core:model` does not type an installed agent's own `env`, so the target's env is
            // the fallback here (Rune does the same when the install carries none).
            val env = platform?.let(agent::binaryEnv) ?: emptyMap()
            return StoredAgentConfig(
                id = registryId,
                configId = registryId,
                name = agent.name,
                templateId = agent.id,
                command = installed.command,
                args = installed.args,
                env = env,
            )
        }
        val npx = agent.distributionObject("npx")
        if (npx != null) {
            val pkg = npx.str("package") ?: return null
            return StoredAgentConfig(
                id = registryId,
                configId = registryId,
                name = agent.name,
                templateId = agent.id,
                command = "npx",
                args = listOf("-y", pkg) + npx.strList("args"),
                env = npx.strMap("env"),
            )
        }
        val uvx = agent.distributionObject("uvx")
        if (uvx != null) {
            val pkg = uvx.str("package") ?: return null
            return StoredAgentConfig(
                id = registryId,
                configId = registryId,
                name = agent.name,
                templateId = agent.id,
                command = "uvx",
                args = listOf(pkg) + uvx.strList("args"),
                env = uvx.strMap("env"),
            )
        }
        return null
    }

    /** `linux-x86_64`: the host's platform key inside `distribution.binary` (`agents.rs:444-456`). */
    fun platformArch(catalog: AcpCatalog): String {
        val os = if (catalog.host.os == "macos") "darwin" else catalog.host.os
        return "$os-${catalog.host.arch}"
    }

    private fun statusOf(status: CatalogAgentStatus): AgentStatus = when (status.value) {
        "ready" -> AgentStatus.Ready
        "install-required" -> AgentStatus.InstallRequired
        "needs-runtime" -> AgentStatus.NeedsRuntime
        "manual-install" -> AgentStatus.ManualInstall
        else -> AgentStatus.Unavailable
    }

    private fun runtimeLauncher(agent: CatalogAgent): String? = when {
        agent.distributionObject("npx")?.str("package") != null -> "npx"
        agent.distributionObject("uvx")?.str("package") != null -> "uvx"
        else -> null
    }

    private fun reasonFor(status: AgentStatus, name: String, launcher: String?): String? = when (status) {
        AgentStatus.Ready, AgentStatus.InstallRequired -> null
        AgentStatus.Unavailable -> "This agent is not available for your platform."
        AgentStatus.NeedsRuntime -> if (launcher == "uvx") {
            "Install uv so uvx is available on your PATH."
        } else {
            "Install Node.js so npx is available on your PATH."
        }
        AgentStatus.ManualInstall -> "Install $name from the vendor and ensure it is on your PATH."
    }
}

// ---- JSON reads the model module keeps private -------------------------------------------

internal fun JsonObject.str(key: String): String? =
    (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

internal fun JsonObject.int(key: String): Int? =
    (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.intOrNull

internal fun JsonObject.boolean(key: String): Boolean? =
    (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull

internal fun JsonObject.strList(key: String): List<String> =
    (this[key] as? JsonArray)?.mapNotNull { (it as? JsonPrimitive)?.takeIf { p -> p.isString }?.content }
        ?: emptyList()

internal fun JsonObject.strMap(key: String): Map<String, String> =
    (this[key] as? JsonObject)?.mapNotNull { (k, v) ->
        (v as? JsonPrimitive)?.takeIf { it.isString }?.content?.let { k to it }
    }?.toMap() ?: emptyMap()

/** A catalog agent's `distribution` sub-object by transport (`npx`, `uvx`, `binary`). */
internal fun CatalogAgent.distributionObject(transport: String): JsonObject? =
    ((distribution as? JsonObject)?.get(transport) as? JsonObject)

/** The env a binary distribution target carries for [platform] (`entries.rs:262-268`). */
internal fun CatalogAgent.binaryEnv(platform: String): Map<String, String> =
    (distributionObject("binary")?.get(platform) as? JsonObject)?.strMap("env") ?: emptyMap()
