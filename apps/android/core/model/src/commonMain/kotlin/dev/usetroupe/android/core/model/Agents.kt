@file:OptIn(ExperimentalSerializationApi::class)

package dev.usetroupe.android.core.model

import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

// Live agents, agent configs, the catalog and the composer's session controls
// (`crates/troupe-protocol/src/ws/agents.rs`; `src-tauri/src/acp/`; `src-tauri/src/web/ws/`).

/** One element of `list_agents` and of the `agents` watch state (`agents.rs` `WsAgentSummary`). */
@Serializable
data class WsAgentSummary(
    val id: AgentId,
    val name: String,
    val configId: String? = null,
    val namespace: String? = null,
    val capabilities: AgentCapabilities,
    /** The chats this live agent owns: reuse it instead of spawning. */
    val ownsSession: List<SessionId>? = null,
    /** Owned chats the agent works in outside a prompt turn. */
    val workingSessions: List<SessionId>? = null,
    val backgroundCommands: AgentBackgroundCommands? = null,
)

/**
 * Agent capabilities from `initialize` (`agents.rs` `AgentCapabilities`). A sub-object's
 * presence means supported, so `"sessionCapabilities": {}` differs from an absent key.
 */
@Serializable
data class AgentCapabilities(
    val loadSession: Boolean? = null,
    val sessionCapabilities: SessionCapabilities? = null,
    val auth: AuthCapabilities? = null,
    val mcpCapabilities: McpCapabilities? = null,
    val promptCapabilities: PromptCapabilities? = null,
    @SerialName("_meta") val meta: JsonObject? = null,
) {
    /**
     * The agent takes a message into its running turn (`steer_prompt`): `_meta.steering.supported`
     * is `true`, which the host copies from the agent's `initialize` (`src-tauri/src/acp/manager/steer.rs`).
     */
    val canSteer: Boolean
        get() = ((meta?.get("steering") as? JsonObject)?.get("supported") as? JsonPrimitive)?.let { !it.isString && it.content == "true" } == true

    /** The reopen path for a chat without a live agent (`src/renderer/lib/acp-resume-policy.ts`). */
    val reopenMethod: WsRequestType?
        get() = when {
            sessionCapabilities?.resume != null -> WsRequestType.ResumeSession
            loadSession == true -> WsRequestType.LoadSession
            else -> null
        }
}

/** Optional session methods the agent serves; presence means supported (`agents.rs` `SessionCapabilities`). */
@Serializable
data class SessionCapabilities(
    val resume: JsonElement? = null,
    val close: JsonElement? = null,
    val list: JsonElement? = null,
    val delete: JsonElement? = null,
    val additionalDirectories: JsonElement? = null,
)

/** Whether the agent can sign out (`agents.rs` `AuthCapabilities`). */
@Serializable
data class AuthCapabilities(val logout: JsonElement? = null)

/** MCP transports the agent accepts (`agents.rs` `McpCapabilities`). */
@Serializable
data class McpCapabilities(val http: Boolean? = null, val sse: Boolean? = null, val acp: Boolean? = null)

/** Prompt content kinds the agent accepts (`agents.rs` `PromptCapabilities`). */
@Serializable
data class PromptCapabilities(
    val image: Boolean? = null,
    val audio: Boolean? = null,
    val embeddedContext: Boolean? = null,
)

/** Commands an agent left running, by owned session id (`agents.rs` `AgentBackgroundCommands`). */
@Serializable
data class AgentBackgroundCommands(val revision: Long, val sessions: Map<String, List<BackgroundCommand>>)

/** A command left running after its tool call ended (`agents.rs` `BackgroundCommand`, state flattened). */
@Serializable
data class BackgroundCommand(
    val toolCallId: String,
    val title: String,
    val command: String? = null,
    val startedAtMs: Long,
    val state: BackgroundCommandState,
    val endedAtMs: Long? = null,
)

/**
 * How to launch an agent (`src-tauri/src/acp/config.rs` `AgentConfig`, `deny_unknown_fields`).
 * [name], [command] and [configId] must be non-empty after trim.
 */
@Serializable
data class AgentConfig(
    val configId: String? = null,
    val name: String,
    val command: String,
    @EncodeDefault val args: List<String> = emptyList(),
    @EncodeDefault val env: Map<String, String> = emptyMap(),
    @EncodeDefault val allowTerminal: Boolean = false,
)

/**
 * `spawn_agent` request (`src-tauri/src/web/ws/agents.rs` `SpawnAgentPayload`). [sessionId]
 * names an existing chat the agent opens.
 */
@Serializable
data class SpawnAgentPayload(
    val config: AgentConfig,
    val projectId: ProjectId? = null,
    val sessionId: SessionId? = null,
)

/**
 * `kill_agent` request (`src-tauri/src/web/ws/agents.rs` `KillAgentPayload`, the name in
 * `crates/troupe-protocol/src/ws/names.rs`): ends one agent process. Reply `{}`.
 */
@Serializable
data class KillAgentPayload(val agentId: AgentId)

/** `spawn_agent` reply, authoritative over `agent_spawned` (`src-tauri/src/acp/manager/mod.rs` `SpawnOutcome`). */
@Serializable
data class SpawnOutcome(
    val agentId: AgentId,
    val capabilities: AgentCapabilities,
    /** ACP auth methods (`events.rs` `AuthMethodInfo`), kept raw for the agent sign-in flow. */
    val authMethods: List<JsonElement>,
    val hostAuthReady: Boolean,
    val stableNamespace: String? = null,
)

/**
 * `create_session` request (`src-tauri/src/web/ws/projects.rs` `CreateSessionPayload`).
 * [cwd] is required for a project chat and omitted for a quick chat (`kind = "quick"`).
 */
@Serializable
data class CreateSessionPayload(
    val agentId: AgentId,
    val cwd: String? = null,
    /** ACP `McpServer` entries, kept raw. */
    @EncodeDefault val mcpServers: List<JsonElement> = emptyList(),
    @EncodeDefault val ephemeral: Boolean = false,
    val promotable: Boolean? = null,
    val additionalDirectories: List<String>? = null,
    val projectId: ProjectId? = null,
    val kind: String? = null,
) : MayHoldSecrets {
    override val holdsSecrets: Boolean get() = mcpServers.isNotEmpty()

    override fun toString(): String =
        "CreateSessionPayload(agentId=$agentId, cwd=$cwd, mcpServers=${mcpServers.size}, projectId=$projectId, kind=$kind)"
}

/** `create_session` reply (`src-tauri/src/acp/manager/mod.rs` `NewSessionOutcome`). */
@Serializable
data class NewSessionOutcome(
    val sessionId: SessionId,
    val modes: SessionModeState? = null,
    val models: SessionModelState? = null,
    val configOptions: List<SessionConfigOption>? = null,
    /** The canonical folder of a quick chat. */
    val cwd: String? = null,
)

/**
 * `load_session` / `resume_session` request (`projects.rs` `LoadResumeSessionPayload`).
 * Absent [mcpServers] reopens without a client MCP list; present (even `[]`) connects them.
 */
@Serializable
data class SessionReopenPayload(
    val agentId: AgentId,
    val sessionId: SessionId,
    val cwd: String,
    val additionalDirectories: List<String>? = null,
    val mcpServers: List<JsonElement>? = null,
) : MayHoldSecrets {
    override val holdsSecrets: Boolean get() = !mcpServers.isNullOrEmpty()

    override fun toString(): String =
        "SessionReopenPayload(agentId=$agentId, sessionId=$sessionId, cwd=$cwd, mcpServers=${mcpServers?.size})"
}

/**
 * `load_session` / `resume_session` reply (`src-tauri/src/acp/manager/reopen.rs`
 * `SessionReopenOutcome`); a resume also writes `replaySnapshot: null` (`ws/lifecycle.rs`).
 */
@Serializable
data class SessionReopenOutcome(
    val modes: SessionModeState? = null,
    val models: SessionModelState? = null,
    val configOptions: List<SessionConfigOption>? = null,
    val replaySnapshot: JsonElement? = null,
)

/** `list_acp_catalog` request (`src-tauri/src/web/ws/agents.rs` `ListAcpCatalogPayload`). */
@Serializable
data class ListAcpCatalogPayload(val refresh: Boolean? = null)

/** `list_acp_catalog` reply (`src-tauri/src/acp/catalog.rs` `AcpCatalog`). Catalog agent `x` maps to config id `acp-registry:x`. */
@Serializable
data class AcpCatalog(val host: HostCapability, val agents: List<CatalogAgent>)

/** Host OS, arch and runtime availability (`catalog.rs` `HostCapability`); runtimes mixes booleans and numbers. */
@Serializable
data class HostCapability(val os: String, val arch: String, val runtimes: JsonObject)

/** One catalog entry (`catalog.rs` `CatalogAgent`). */
@Serializable
data class CatalogAgent(
    val id: String,
    val name: String,
    val version: String,
    val description: String,
    val source: CatalogSource,
    val distribution: JsonElement,
    val runtimeRequirements: List<String>,
    val status: CatalogAgentStatus,
    val platformTargets: List<PlatformTarget>,
    val installed: InstalledCatalogInfo? = null,
)

@Serializable
data class PlatformTarget(val os: String, val arch: String)

/** The host-resolved launch command of an installed catalog agent (`catalog.rs` `InstalledCatalogInfo`). */
@Serializable
data class InstalledCatalogInfo(val command: String, val args: List<String>, val version: String? = null)

/** `get_acp_agent_overlay` reply (`src-tauri/src/acp/troupe_overlay.rs` `AgentOverlayPresentation`). */
@Serializable
data class AgentOverlayPresentation(
    val overrides: List<AgentOverride>,
    val source: OverlaySource,
    val fetchedAt: String? = null,
)

/** Display overrides for one agent id (`troupe_overlay.rs` `AgentOverride`). [icon] is raw SVG: sanitize before drawing. */
@Serializable
data class AgentOverride(
    val id: String,
    val name: String? = null,
    val hidden: Boolean = false,
    val icon: String? = null,
    val brandColor: AgentBrandColor? = null,
)

/** The colour a single-colour logo is drawn in, per theme (`troupe_overlay.rs` `AgentBrandColor`). */
@Serializable
data class AgentBrandColor(val light: String, val dark: String, val gradient: JsonElement? = null)

/** `store_read` request (`payloads.rs` `StoreReadPayload`), e.g. key `shared/lww/acp/agents`. */
@Serializable
data class StoreReadPayload(val key: String)

/** `store_read` reply (`payloads.rs` `StoreReadReply`). Revision `0` means the key is absent. */
@Serializable
data class StoreReadReply(val value: JsonElement, val revision: Long, val clientInstanceId: String? = null) {
    // A stored value can hold a connector's secrets.
    override fun toString(): String = "StoreReadReply(revision=$revision)"
}

/**
 * `store_write` request (`payloads.rs` `StoreWritePayload`). A `shared/lww/` key needs [baseRevision],
 * the revision the value came from: the host merges what this write changed field by field. A
 * `shared/cas/` key needs [expected], the whole stored value this one replaces (`JsonNull`: the key
 * must be absent), and a [commandId]; any other stored value is `STORE_CAS_FAILED`.
 */
@Serializable
data class StoreWritePayload(
    val key: String,
    val value: JsonElement,
    val baseRevision: Long? = null,
    val expected: JsonElement? = null,
    val commandId: String? = null,
) {
    override fun toString(): String = "StoreWritePayload($key, baseRevision=$baseRevision, commandId=$commandId)"
}

/**
 * `store_write` reply (`payloads.rs` `StoreDeviceWriteReply`, `StoreSharedWriteReply`). A shared
 * key's has the [value] as it is stored now, [merged] with what others wrote.
 */
@Serializable
data class StoreWriteReply(val revision: Long, val value: JsonElement? = null, val merged: Boolean? = null) {
    override fun toString(): String = "StoreWriteReply(revision=$revision, merged=$merged)"
}
