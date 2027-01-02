package dev.usetroupe.android.core.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlin.jvm.JvmInline

/** One subscription login of a provider on the host; the built-in one is `default`. */
@JvmInline
@Serializable
value class AccountId(val value: String) {
    override fun toString(): String = value
}

/**
 * The agents whose logins the host keeps as accounts. [wire] is the provider's part of every
 * request name, [configId] the agent the accounts belong to (`src/shared/types/claude-accounts.types.ts` and its two siblings).
 */
enum class AccountProvider(val wire: String, val configId: String, val label: String) {
    Claude("claude", "acp-registry:claude-acp", "Claude"),
    Codex("codex", "acp-registry:codex-acp", "Codex"),
    Antigravity("antigravity", "acp-registry:antigravity-acp", "Antigravity"),
    ;

    val methods: AccountMethods = AccountMethods(wire)

    companion object {
        /** The provider an agent's logins belong to; null for an agent without accounts. */
        fun forConfig(configId: String?): AccountProvider? = entries.firstOrNull { it.configId == configId }
    }
}

/**
 * The account requests of one provider (`crates/troupe-protocol/src/ws/names.rs`, answered by
 * `src-tauri/src/web/ws/{claude,codex,antigravity}_accounts.rs`). The two lists need View, every
 * other one Write (`src-tauri/src/web/capabilities.rs` `ws_requirement`).
 */
class AccountMethods internal constructor(wire: String) {
    val listAccounts = WsMethod(WsRequestType("list_${wire}_accounts"), Empty.serializer(), AccountsSnapshot.serializer())
    val listUsage = WsMethod(WsRequestType("list_${wire}_usage"), ListUsagePayload.serializer(), AccountUsageList.serializer())
    val setDefault = WsMethod(WsRequestType("set_default_${wire}_account"), AccountPayload.serializer(), Empty.serializer())
    val setProjectAccount =
        WsMethod(WsRequestType("set_project_${wire}_account"), ProjectAccountPayload.serializer(), AccountChoiceReply.serializer())
    val setChatAccount =
        WsMethod(WsRequestType("set_chat_${wire}_account"), ChatAccountPayload.serializer(), AccountChoiceReply.serializer())
    val setAutoSwitch = WsMethod(WsRequestType("set_${wire}_auto_switch"), AutoSwitchPayload.serializer(), Empty.serializer())
    val setResume = WsMethod(WsRequestType("set_${wire}_resume"), ScheduleResumePayload.serializer(), Empty.serializer())
    val add = WsMethod(WsRequestType("add_${wire}_account"), AddAccountPayload.serializer(), AddedAccount.serializer())
    val rename = WsMethod(WsRequestType("rename_${wire}_account"), RenameAccountPayload.serializer(), Empty.serializer())
    val remove = WsMethod(WsRequestType("remove_${wire}_account"), AccountPayload.serializer(), RemovedAccount.serializer())
}

/** The sign-in requests that work from another device. `claude_account_login` is left out: it needs the host itself. */
object AccountSignInMethods {
    val StartClaudeLink = WsMethod(WsRequestType("start_claude_link_login"), AccountPayload.serializer(), ClaudeLoginLink.serializer())
    val FinishClaudeLink = WsMethod(WsRequestType("finish_claude_link_login"), ClaudeLoginCode.serializer(), Empty.serializer())
    val CancelClaude = WsMethod(WsRequestType("cancel_claude_login"), AccountPayload.serializer(), ClaudeLoginCancelled.serializer())

    /** Starts an agent on the account's own login folder; `authenticate_agent` then signs it in. */
    val StartCodex = WsMethod(WsRequestType("start_codex_account_login"), AccountAgentPayload.serializer(), SpawnOutcome.serializer())
    val StartAntigravity =
        WsMethod(WsRequestType("start_antigravity_account_login"), AccountAgentPayload.serializer(), SpawnOutcome.serializer())
}

/** Runs one Antigravity usage check, which starts that agent; its list reply never does. */
val CheckAntigravityUsage =
    WsMethod(WsRequestType("check_antigravity_usage"), AccountAgentPayload.serializer(), CheckedAccountUsage.serializer())

/**
 * One account in a [AccountsSnapshot]. [signedIn] is null when the host could not tell. The name is
 * the user's own text and can be an email, so [toString] leaves it out.
 */
@Serializable
data class AccountEntry(
    val id: AccountId,
    val name: String,
    val builtin: Boolean = false,
    val signedIn: Boolean? = null,
) {
    override fun toString(): String = "AccountEntry(id=$id, builtin=$builtin, signedIn=$signedIn)"
}

/** `list_*_accounts` reply: the accounts and what runs on which, by project and by chat. */
@Serializable
data class AccountsSnapshot(
    val accounts: List<AccountEntry>,
    val defaultAccountId: AccountId,
    val projectAccounts: Map<String, AccountId> = emptyMap(),
    val chatAccounts: Map<String, AccountId> = emptyMap(),
    val autoSwitch: Boolean = false,
)

/** `list_*_usage` request; [force] reads again past the host's own five minute copy. */
@Serializable
data class ListUsagePayload(val force: Boolean? = null)

@Serializable
data class AccountUsageList(val usage: List<AccountUsageEntry>)

@Serializable
data class CheckedAccountUsage(val usage: AccountUsageEntry)

/** What the last read of an account's usage came to. */
@Serializable
enum class AccountUsageStatus {
    @SerialName("ok")
    Ok,

    /** The login works and has no plan windows, such as an API key. */
    @SerialName("unavailable")
    Unavailable,

    @SerialName("signed_out")
    SignedOut,

    @SerialName("error")
    Error,

    /** Antigravity only: no check has run yet. */
    @SerialName("not_checked")
    NotChecked,
}

/** One account's usage. Claude names its plan [subscriptionType], the other two [planType]. */
@Serializable
data class AccountUsageEntry(
    val accountId: AccountId,
    val status: AccountUsageStatus = AccountUsageStatus.Error,
    val subscriptionType: String? = null,
    val planType: String? = null,
    val windows: List<AccountUsageWindow> = emptyList(),
    /** Epoch ms of the read, `0` before the first one. */
    val checkedAt: Long = 0,
    val message: String? = null,
) {
    override fun toString(): String = "AccountUsageEntry(accountId=$accountId, status=$status, checkedAt=$checkedAt)"
}

/**
 * One usage window. [kind] is `session`, `weekly_all` or `weekly_scoped` (with [scope]) for Claude,
 * `session` or `weekly` for Codex, and `model` (with [label]) for Antigravity.
 */
@Serializable
data class AccountUsageWindow(
    val kind: String,
    val scope: String? = null,
    val label: String? = null,
    val modelId: String? = null,
    /** Percent used, 0 to 100, also where [label] says "Remaining". */
    val percent: Double = 0.0,
    /** ISO 8601, null while the window has not started or no time was named. */
    val resetsAt: String? = null,
)

@Serializable
data class AccountPayload(val accountId: AccountId)

/** `set_project_*_account` request; a null [accountId] puts the project back on the default account. */
@Serializable
data class ProjectAccountPayload(
    val projectId: ProjectId,
    val accountId: AccountId? = null,
    val expectedAccountId: AccountId? = null,
)

/** `set_chat_*_account` request; with [expectedAccountId] it changes nothing once the chat is on another account. */
@Serializable
data class ChatAccountPayload(
    val projectId: ProjectId,
    val sessionId: SessionId,
    val accountId: AccountId? = null,
    val expectedAccountId: AccountId? = null,
)

/** [applied] is false when the project or chat was no longer on the expected account. */
@Serializable
data class AccountChoiceReply(val applied: Boolean)

@Serializable
data class AutoSwitchPayload(val enabled: Boolean)

/** `set_*_resume` request: send the stopped chat on at [at] (epoch ms); null cancels. */
@Serializable
data class ScheduleResumePayload(val sessionId: SessionId, val at: Long? = null)

@Serializable
data class AddAccountPayload(val name: String) {
    override fun toString(): String = "AddAccountPayload"
}

@Serializable
data class AddedAccount(val id: AccountId, val name: String, val createdAt: Long = 0) {
    override fun toString(): String = "AddedAccount(id=$id)"
}

@Serializable
data class RenameAccountPayload(val accountId: AccountId, val name: String) {
    override fun toString(): String = "RenameAccountPayload(accountId=$accountId)"
}

/** `remove_*_account` reply: what fell back to the default account. */
@Serializable
data class RemovedAccount(val movedProjectIds: List<String> = emptyList(), val movedChatIds: List<String> = emptyList())

/** The page to sign in on; it carries the sign-in's own secrets. */
@Serializable
data class ClaudeLoginLink(val url: String) {
    override fun toString(): String = "ClaudeLoginLink"
}

@Serializable
data class ClaudeLoginCode(val accountId: AccountId, val code: String) : MayHoldSecrets {
    override val holdsSecrets: Boolean get() = true

    override fun toString(): String = "ClaudeLoginCode(accountId=$accountId)"
}

@Serializable
data class ClaudeLoginCancelled(val cancelled: Boolean)

@Serializable
data class AccountAgentPayload(val accountId: AccountId, val config: AgentConfig)

/**
 * The plan part of a `usage_update` event (`src-tauri/src/acp/events.rs` `UsageUpdateEvent`): Claude
 * only. [limitReached] stops the chat, [rateLimit] does not.
 */
@Serializable
data class PlanLimitUpdate(val rateLimit: PlanRateLimit? = null, val limitReached: PlanRateLimit? = null)

/** `ClaudeRateLimit` (`src-tauri/src/acp/claude_accounts/usage.rs`). [resetsAt] is in epoch seconds. */
@Serializable
data class PlanRateLimit(
    val status: String,
    val resetsAt: Long? = null,
    /** `five_hour`, `seven_day`, `seven_day_opus` or `seven_day_sonnet`. */
    val kind: String? = null,
    val percent: Double? = null,
    val overageInUse: Boolean = false,
)

/**
 * A `claude_limit_action`, `codex_limit_action` or `antigravity_limit_action` event: what the host did
 * by itself about a chat at its limit (`src-tauri/src/acp/claude_limit/mod.rs`). [action] is
 * `switched`, `resume_scheduled`, `resume_cancelled`, `resumed` or `failed`.
 */
@Serializable
data class LimitAction(
    val sessionId: SessionId,
    val action: String,
    val at: Long? = null,
    val to: AccountRef? = null,
    val reason: String? = null,
) {
    override fun toString(): String = "LimitAction(sessionId=$sessionId, action=$action, at=$at, to=$to)"
}

@Serializable
data class AccountRef(val id: AccountId, val name: String) {
    override fun toString(): String = "AccountRef(id=$id)"
}
