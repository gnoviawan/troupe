package dev.usetroupe.android.feature.settings.accounts

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.agents.SignInEvent
import dev.usetroupe.android.feature.settings.agents.SignInUi

/** How much of one window is used. */
@Immutable
data class UsageLine(
    /** "5-hour limit". */
    val title: String,
    /** "71%, resets 18:40". */
    val says: String,
    /** 0 to 1. */
    val used: Float,
    /** Nearly full: the bar is amber. */
    val warns: Boolean = false,
)

/** One login. [name] is what the person typed and can be an email, so [toString] leaves it out. */
@Immutable
data class SettingsAccount(
    val id: String,
    val name: String,
    /** The plan, the state of the login, and whether new chats use it. */
    val says: String?,
    val warns: Boolean = false,
    /** New chats use it. */
    val isDefault: Boolean = false,
    /** It can take new chats: it is signed in. */
    val canUse: Boolean = true,
    val needsSignIn: Boolean = false,
    /** The login the agent had by itself. It stays, whatever happens to the others. */
    val builtin: Boolean = false,
    val windows: List<UsageLine> = emptyList(),
    /** Why there are no windows, or how old they are. */
    val note: String? = null,
) {
    override fun toString(): String = "SettingsAccount(id=$id, isDefault=$isDefault, needsSignIn=$needsSignIn, windows=${windows.size})"
}

@Immutable
data class ProviderAccountsUi(
    val provider: AccountProvider,
    val logo: AgentLogoSpec? = null,
    val accounts: List<SettingsAccount> = emptyList(),
    /** Null hides the switch: with one account there is no next one. */
    val switchesAtLimit: Boolean? = null,
)

sealed interface AccountsList {
    data object Loading : AccountsList

    data object Failed : AccountsList

    data object TooOld : AccountsList

    @Immutable
    data class Ready(val providers: List<ProviderAccountsUi>) : AccountsList
}

/** What is open over the page. */
sealed interface AccountSheet {
    /** @param offered the agents of this computer that take accounts */
    @Immutable
    data class Add(
        val offered: List<AccountProvider>,
        val provider: AccountProvider,
        val name: String = "",
        val saving: Boolean = false,
        val error: String? = null,
    ) : AccountSheet {
        override fun toString(): String = "Add(provider=$provider, saving=$saving)"
    }

    @Immutable
    data class Open(val provider: AccountProvider, val account: SettingsAccount) : AccountSheet

    @Immutable
    data class Rename(
        val provider: AccountProvider,
        val accountId: String,
        val name: String,
        val saving: Boolean = false,
        val error: String? = null,
    ) : AccountSheet {
        override fun toString(): String = "Rename(provider=$provider, accountId=$accountId, saving=$saving)"
    }
}

/** A question before something that cannot be taken back, or that the provider may mind. */
sealed interface AccountQuestion {
    /**
     * @param projects how many projects chose this account
     * @param next the account new chats use after it, when it was the one
     */
    @Immutable
    data class Remove(
        val provider: AccountProvider,
        val account: SettingsAccount,
        val projects: Int = 0,
        val next: SettingsAccount? = null,
    ) : AccountQuestion {
        override fun toString(): String = "Remove(provider=$provider, account=$account, projects=$projects)"
    }

    @Immutable
    data class SwitchAtLimit(val provider: AccountProvider) : AccountQuestion
}

@Immutable
data class AccountsUiState(
    val computer: SettingsComputer? = null,
    val list: AccountsList = AccountsList.Loading,
    val sheet: AccountSheet? = null,
    val question: AccountQuestion? = null,
    val signIn: SignInUi? = null,
    /** Why the last change did not happen, or what it did. */
    val notice: String? = null,
    /** An agent on the computer takes accounts, so one can be added. */
    val canAdd: Boolean = false,
    /** Antigravity's account whose usage is being asked for. */
    val checking: String? = null,
)

sealed interface AccountsEvent {
    data class Use(val provider: AccountProvider, val accountId: String) : AccountsEvent

    data class Open(val provider: AccountProvider, val accountId: String) : AccountsEvent

    data class SignIn(val provider: AccountProvider, val accountId: String) : AccountsEvent

    data class CheckUsage(val accountId: String) : AccountsEvent

    data object StartAdd : AccountsEvent

    data class PickProvider(val provider: AccountProvider) : AccountsEvent

    /** The name in the open sheet. */
    data class NameChange(val name: String) : AccountsEvent {
        override fun toString(): String = "NameChange"
    }

    data object SaveName : AccountsEvent

    data object StartRename : AccountsEvent

    data object AskRemove : AccountsEvent

    data class SetSwitch(val provider: AccountProvider, val on: Boolean) : AccountsEvent

    /** Yes to the open question. */
    data object Confirm : AccountsEvent

    data object CloseQuestion : AccountsEvent

    data object CloseSheet : AccountsEvent

    data object Retry : AccountsEvent

    data class InSignIn(val event: SignInEvent) : AccountsEvent
}

object AccountsCopy {
    const val TITLE = "Accounts and usage"
    const val ADD = "Add an account"
    const val USE = "Use this"
    const val NEW_CHATS = "new chats use this"
    const val PLAN = "{plan} plan"
    const val SIGNED_OUT = "Signed out"
    const val EXPIRED = "Sign in again"
    const val SIGN_IN = "Sign in"
    const val RESETS = "{used}, resets {time}"
    /** Under usage that was not read lately; the desktop's words (`apps/rune/crates/model/src/settings/accounts.rs` `format_checked`). */
    const val UPDATED = "Updated {ago}"
    const val STARTED_AGAIN = "Started again"
    const val NO_WINDOWS = "This login has no limits to show."
    const val NOT_READ = "How much is used could not be read."
    const val NOT_SET_UP = "{agent} is not installed on this computer. Install it under Agents to see how much is used."
    const val NOT_ASKED = "How much is used is not known yet."
    const val CHECK_USAGE = "Check usage"
    const val CHECKING = "Checking usage…"
    const val SWITCH = "Switch at the limit"
    const val SWITCH_DETAIL = "Go on with the next account by itself"

    const val FAILED = "The computer did not send its accounts."
    const val RETRY = "Try again"
    const val TOO_OLD = "Troupe on {name} is too old to show accounts. Update it there."
    const val NONE = "No accounts yet."
    const val NOT_SAVED = "The computer did not save this. Try again."
    const val NO_ANSWER = "The computer did not answer. Try again."

    const val PROVIDER = "Agent"
    const val NAME = "Name"
    const val NAME_NOTE = "Give it a short name. Troupe shows this name, never the email."
    val SUGGESTIONS = listOf("Work", "Personal", "Team")
    const val NAME_EMPTY = "Enter a name."
    const val MAX_NAME = 40
    const val CONTINUE = "Continue"
    const val RENAME = "Rename"
    const val RENAME_TITLE = "Rename account"
    const val REMOVE = "Remove account"

    const val REMOVE_TITLE = "Remove {name}?"
    const val REMOVE_CONFIRM = "Remove"
    const val REMOVE_LOGIN = "{computer} signs out of this account and forgets the login."
    const val REMOVE_CHATS = "Its chats stay and go on with the account of their project. A chat that is working on it now may stop."
    const val REMOVE_ONE_PROJECT = "One project moves to the account new chats use."
    const val REMOVE_PROJECTS = "{count} projects move to the account new chats use."
    const val REMOVE_NEXT = "New chats then use “{name}”."
    const val REMOVE_NEXT_SIGNED_OUT = "New chats then use “{name}”, which is signed out."

    const val SWITCH_TITLE = "Switch {name} accounts by itself?"
    const val SWITCH_CONFIRM = "Turn on anyway"
    const val SWITCH_READ = "Read more"

    /** The provider's own terms, in the desktop's words (`apps/rune/crates/model/src/settings/accounts.rs` `risk`). */
    fun switchRisk(provider: AccountProvider): String = when (provider) {
        AccountProvider.Claude ->
            "Anthropic says Claude plan limits assume ordinary, individual use. Its terms do not allow access by automated means unless Anthropic permits it, and Anthropic can suspend an account without notice."
        AccountProvider.Codex ->
            "OpenAI's terms do not allow getting around rate limits or restrictions. Moving a chat to another account at its Codex limit can count as that. OpenAI's own answer to a Codex limit is to buy credits or use an API key."
        AccountProvider.Antigravity ->
            "Google's Antigravity FAQ says automated account rotation is not supported on consumer plans. Google has suspended Antigravity access for breaking its terms."
    }

    const val SWITCH_SHARED_RISK =
        "A provider can suspend all the accounts of one person together. Safer options are to switch by hand when a chat reaches its limit, buy extra usage or credits, or use an API key."

    fun switchDocs(provider: AccountProvider) =
        "https://usetroupe.dev/docs/agent-setup/${provider.wire}-accounts#risks-of-switching-accounts"

    const val PROJECT_ACCOUNT = "{name} account"
    const val PROJECT_DEFAULT = "The one new chats use"
    const val PROJECT_NOTE = "Chats of this project start on it. A chat that runs keeps the account it has."
}
