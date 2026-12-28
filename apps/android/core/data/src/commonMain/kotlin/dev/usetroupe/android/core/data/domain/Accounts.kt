package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AccountEntry
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AccountUsageEntry
import dev.usetroupe.android.core.model.AccountUsageStatus
import dev.usetroupe.android.core.model.AccountUsageWindow
import dev.usetroupe.android.core.model.AccountsSnapshot
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import kotlin.time.Instant

/** Whether an account's login works. Only [SignedIn] can take a chat. */
enum class SignInState {
    SignedIn,

    SignedOut,

    /** The host still holds the login and the provider refused it: sign in again. */
    Expired,

    /** The host could not tell. */
    Unknown,
}

/** How full a window is; the desktop's 80 and 100 percent (`apps/rune/crates/model/src/settings/accounts.rs` `usage_tone`). */
enum class UsageLevel { Normal, NearLimit, Full }

/** One usage window of an account: how much of it is used and when it starts again. */
data class UsageWindow(
    /** "5-hour limit", "Weekly limit", "Opus weekly limit", or the agent's own words. */
    val title: String,
    /** The window inside a sentence, "5-hour"; null when only [title] names it. */
    val name: String?,
    /** 0 to 100. */
    val percentUsed: Double,
    /** Epoch ms, null while the window has not started. */
    val resetsAt: Long?,
) {
    val level: UsageLevel
        get() = when {
            percentUsed >= FULL -> UsageLevel.Full
            percentUsed >= NEAR -> UsageLevel.NearLimit
            else -> UsageLevel.Normal
        }

    /** Epoch ms; null when its length or its reset is not known. */
    val startedAt: Long?
        get() {
            val hours = if (name == "5-hour") 5 else if (name?.endsWith("weekly") == true) 7 * 24 else return null
            return resetsAt?.minus(hours * 3_600_000L)
        }

    /** False once the reset passed: [percentUsed] then counts a window that is over. */
    fun openAt(nowMs: Long): Boolean = resetsAt == null || resetsAt > nowMs

    private companion object {
        const val FULL = 100.0
        const val NEAR = 80.0
    }
}

/**
 * One account of a provider, ready to draw. [name] is what the user typed and can be an email:
 * show it, never log it. [toString] leaves it out.
 */
data class Account(
    val provider: AccountProvider,
    val id: AccountId,
    val name: String,
    /** The login the agent had before accounts existed: it cannot be renamed away or removed. */
    val builtin: Boolean,
    /** New chats use this one unless their project chose another. */
    val isDefault: Boolean,
    val signIn: SignInState,
    /** "Max", "Plus"; null until usage was read, or with an API key. */
    val plan: String?,
    val windows: List<UsageWindow>,
    val usage: AccountUsageStatus,
    /** Epoch ms of the usage read, null before the first one. */
    val checkedAt: Long?,
    /** Why there are no windows, or what the agent added to them. */
    val message: String?,
    /** [windows] are from an earlier read; the last one did not arrive. */
    val usageIsOld: Boolean = false,
) {
    /** The fullest window that has not started again. */
    fun fullest(nowMs: Long): UsageWindow? = windows.filter { it.openAt(nowMs) }.maxByOrNull { it.percentUsed }

    override fun toString(): String =
        "Account(provider=$provider, id=$id, isDefault=$isDefault, signIn=$signIn, usage=$usage)"
}

/** One provider's accounts and what runs on which, as of the last read. */
data class ProviderAccounts(
    val provider: AccountProvider,
    private val snapshot: AccountsSnapshot,
    private val usage: Map<AccountId, AccountUsageEntry> = emptyMap(),
    /** The last read of the usage did not arrive. */
    private val usageUnread: Boolean = false,
) {
    val accounts: List<Account> = snapshot.accounts.map(::account)

    /** At a limit the computer moves the chat to the next account by itself. */
    val autoSwitch: Boolean get() = snapshot.autoSwitch

    /** False when the computer has only the provider's empty built-in account: nothing to show. */
    val inUse: Boolean get() = accounts.any { !it.builtin || it.signIn != SignInState.SignedOut }

    fun find(id: AccountId?): Account? = accounts.firstOrNull { it.id == id }

    val default: Account? get() = find(snapshot.defaultAccountId)

    /** The account a project chose, null when it follows [default]. */
    fun ownAccountOf(project: ProjectId): Account? = find(snapshot.projectAccounts[project.value])

    /** The account a chat chose, null when it follows its project. */
    fun ownAccountOf(chat: SessionId): Account? = find(snapshot.chatAccounts[chat.value])

    /**
     * The account a chat's next agent starts on: its own, else its project's, else the default
     * (`src-tauri/src/acp/account_choice.rs`). An agent already running keeps the account it
     * started with until the chat reopens.
     */
    fun accountFor(project: ProjectId?, chat: SessionId? = null): Account? =
        chat?.let(::ownAccountOf) ?: project?.let(::ownAccountOf) ?: default

    /**
     * Where a chat on [from] can go: accounts that are signed in, the one with the most room first
     * and the full ones left out. Antigravity's usage is only as fresh as its last check, so there it
     * decides nothing (`apps/rune/crates/model/src/settings/limits.rs` `alternatives`).
     */
    fun alternatives(from: AccountId?, nowMs: Long): List<Account> {
        val others = accounts.filter { it.id != from }
        if (provider == AccountProvider.Antigravity) return others.filter { it.signIn == SignInState.SignedIn || it.signIn == SignInState.Expired }
        return others
            .filter { it.signIn == SignInState.SignedIn }
            .map { it to (it.fullest(nowMs)?.percentUsed ?: 0.0) }
            .filter { (_, used) -> used < 100.0 }
            .sortedBy { (_, used) -> used }
            .map { (account, _) -> account }
    }

    internal fun withUsage(read: List<AccountUsageEntry>): ProviderAccounts = copy(usage = usage + read.associateBy { it.accountId }, usageUnread = false)

    internal fun withUnreadUsage(): ProviderAccounts = copy(usageUnread = true)

    internal fun withSnapshot(next: AccountsSnapshot): ProviderAccounts = copy(snapshot = next)

    /** The same choices hold: an agent started under [other] would start on the same account now. */
    internal fun choosesLike(other: ProviderAccounts): Boolean =
        snapshot.defaultAccountId == other.snapshot.defaultAccountId && snapshot.projectAccounts == other.snapshot.projectAccounts

    internal val projectsDiffer: Boolean get() = snapshot.projectAccounts.isNotEmpty()

    internal val chatsWithOwnAccount: Set<String> get() = snapshot.chatAccounts.keys

    private fun account(entry: AccountEntry): Account {
        val read = usage[entry.id]
        return Account(
            provider = provider,
            id = entry.id,
            name = entry.name,
            builtin = entry.builtin,
            isDefault = entry.id == snapshot.defaultAccountId,
            signIn = signInState(entry.signedIn, read?.status),
            plan = (read?.subscriptionType ?: read?.planType)?.takeIf { it.isNotBlank() }?.replaceFirstChar { it.uppercaseChar() },
            windows = read?.takeIf { it.status == AccountUsageStatus.Ok }?.windows.orEmpty().map(::usageWindow),
            usage = read?.status ?: if (usageUnread) AccountUsageStatus.Error else AccountUsageStatus.NotChecked,
            checkedAt = read?.checkedAt?.takeIf { it > 0 },
            message = read?.message,
            usageIsOld = read != null && usageUnread,
        )
    }
}

private fun signInState(signedIn: Boolean?, usage: AccountUsageStatus?): SignInState = when (signedIn) {
    false -> SignInState.SignedOut
    true -> if (usage == AccountUsageStatus.SignedOut) SignInState.Expired else SignInState.SignedIn
    null -> if (usage == AccountUsageStatus.SignedOut) SignInState.SignedOut else SignInState.Unknown
}

private fun usageWindow(window: AccountUsageWindow): UsageWindow {
    val name = limitName(window.kind, window.scope)
    // Antigravity names the window "… Remaining" while the host sends the percent used.
    val own = window.label?.removeSuffix(" Remaining")?.ifBlank { null } ?: window.modelId
    return UsageWindow(
        title = name?.let { "${it.replaceFirstChar(Char::uppercaseChar)} limit" } ?: own ?: "Usage limit",
        name = name,
        percentUsed = window.percent.coerceIn(0.0, 100.0),
        resetsAt = window.resetsAt?.let(Instant::parseOrNull)?.toEpochMilliseconds(),
    )
}

/**
 * A window as a sentence names it. The kinds of the usage reads and of a live Claude limit
 * (`src-tauri/src/acp/claude_limit/mod.rs` `window_name`) meet here.
 */
internal fun limitName(kind: String?, scope: String? = null): String? = when (kind) {
    "session", "five_hour" -> "5-hour"
    "weekly", "weekly_all", "seven_day" -> "weekly"
    "weekly_scoped" -> if (scope.isNullOrBlank()) "weekly" else "$scope weekly"
    "seven_day_opus" -> "Opus weekly"
    "seven_day_sonnet" -> "Sonnet weekly"
    else -> null
}
