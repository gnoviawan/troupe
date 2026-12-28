package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.decodeFromJsonElement

// Installing an agent, signing it in, and what agents may start themselves. The handlers are
// `src-tauri/src/web/ws/agents.rs` and `src-tauri/src/web/ws/subagents.rs`.

/** Installing an agent and signing it in. Each one needs Write on the host. */
object AgentSetupMethods {
    val Install = WsMethod(WsRequestType("install_acp_agent"), InstallAgentPayload.serializer(), InstalledAgent.serializer())

    /** Answers when the sign-in is over, which waits for the person: this request has no time limit. */
    val Authenticate = WsMethod(WsRequestType("authenticate_agent"), AuthenticateAgentPayload.serializer(), Empty.serializer())

    val DeliverRedirect =
        WsMethod(WsRequestType("acp_deliver_auth_redirect"), DeliverRedirectPayload.serializer(), DeliveredRedirect.serializer())
}

/** [agentId] is the catalog's id, `gemini`, not the config's. */
@Serializable
data class InstallAgentPayload(val agentId: String)

/** The launch command the host now has; `list_acp_catalog` says it too. */
@Serializable
data class InstalledAgent(val command: String, val args: List<String> = emptyList())

@Serializable
data class AuthenticateAgentPayload(val agentId: AgentId, val methodId: String)

/** The address on the computer itself a sign-in page ended on. It carries the login's code. */
@Serializable
data class DeliverRedirectPayload(val agentId: AgentId, val url: String) : MayHoldSecrets {
    override val holdsSecrets: Boolean get() = true

    override fun toString(): String = "DeliverRedirectPayload(agentId=$agentId)"
}

/** The HTTP status the agent's own listener answered with; null in the receipt of a resend, which says only that it was delivered. */
@Serializable
data class DeliveredRedirect(val status: Int? = null) {
    val accepted: Boolean get() = status == null || status in 200..<400
}

/** One way an agent signs in (`src-tauri/src/acp/events.rs` `AuthMethodInfo`). */
@Serializable
data class AgentAuthMethod(
    val id: String,
    val name: String,
    val description: String? = null,
    /** `agent`, or `terminal` and `env_var`, which need the computer itself. */
    val type: String = "agent",
    /** It asks for a key instead of a page. */
    val takesApiKey: Boolean = false,
) {
    val worksFromHere: Boolean get() = type == "agent" && !takesApiKey
}

/** [SpawnOutcome.authMethods]; an entry this app does not read is left out. */
val SpawnOutcome.signInMethods: List<AgentAuthMethod>
    get() = authMethods.mapNotNull { runCatching { TroupeJson.decodeFromJsonElement<AgentAuthMethod>(it) }.getOrNull() }

/** What a signing-in agent asks of the person, from the `agents` watch. The links and codes are secrets. */
sealed interface AgentSignInNotice {
    val agentId: AgentId

    /** The agent wants a page opened (`events.rs` `BrowserOpenRequestEvent`). */
    @Serializable
    data class OpenPage(
        override val agentId: AgentId,
        val url: String,
        /** It already opened on the computer, and nothing has to be sent back. */
        val agentOpened: Boolean = false,
    ) : AgentSignInNotice {
        override fun toString(): String = "OpenPage(agentId=$agentId, agentOpened=$agentOpened)"
    }

    /** A page and the code to enter there (`events.rs` `AgentSignInRequestEvent`). */
    @Serializable
    data class EnterCode(override val agentId: AgentId, val requestId: String, val url: String, val message: String) : AgentSignInNotice {
        override fun toString(): String = "EnterCode(agentId=$agentId, requestId=$requestId)"
    }

    /** The host no longer waits for [requestId] (`events.rs` `AgentSignInResolvedEvent`). */
    @Serializable
    data class Settled(override val agentId: AgentId, val requestId: String) : AgentSignInNotice

    companion object {
        /** The notice in an `agents` delta; null for any other delta, or one that does not read. */
        fun of(delta: AgentsDelta): AgentSignInNotice? = runCatching {
            when (delta.event.value) {
                "browser_open_request" -> TroupeJson.decodeFromJsonElement<OpenPage>(delta.payload)
                "agent_sign_in_request" -> TroupeJson.decodeFromJsonElement<EnterCode>(delta.payload)
                "agent_sign_in_resolved" -> TroupeJson.decodeFromJsonElement<Settled>(delta.payload)
                else -> null
            }
        }.getOrNull()
    }
}

/** What agents of this host may start themselves. Reading needs View, changing Write. */
object SubagentSettingsMethods {
    val Get = WsMethod(WsRequestType("subagent_settings_get"), Empty.serializer(), SubagentSettings.serializer())
    val Set = WsMethod(WsRequestType("subagent_settings_set"), SubagentSettingsChange.serializer(), SubagentSettings.serializer())
}

/** The reply of both requests (`subagents.rs` `settings_view`). */
@Serializable
data class SubagentSettings(
    val enabled: Boolean,
    val maxRunning: Int,
    /** 1: a subagent starts none of its own. */
    val maxDepth: Int,
    val profiles: List<SubagentProfile> = emptyList(),
) {
    companion object {
        /** `src-tauri/src/acp/orchestrator/settings.rs` `MAX_RUNNING_BOUNDS` and `MAX_DEPTH_BOUNDS`. */
        val RUNNING = 1..8
        val DEPTH = 1..4
    }
}

/** One kind of subagent an agent can ask for. */
@Serializable
data class SubagentProfile(
    val id: String,
    val agentId: String,
    val agentName: String? = null,
    val enabled: Boolean = true,
    val model: String? = null,
    val mode: String? = null,
    /** What it starts with, by the id of the agent's own option. */
    val configOptions: Map<String, String> = emptyMap(),
    /** `ask`, or `allowAll`: the host then answers this subagent's requests itself. */
    val approvals: String = "ask",
    val description: String? = null,
    /** Every ready agent has one like this until somebody writes a profile for it. */
    val implicit: Boolean = false,
) {
    val asksFirst: Boolean get() = approvals == "ask"
}

/** `subagent_settings_set`: a field that is left out keeps its value. */
@Serializable
data class SubagentSettingsChange(val enabled: Boolean? = null, val maxRunning: Int? = null, val maxDepth: Int? = null)
