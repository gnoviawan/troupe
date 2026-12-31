package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.Account
import dev.usetroupe.android.core.data.domain.AccountResult
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ProviderAccounts
import dev.usetroupe.android.core.data.domain.SetupResult
import dev.usetroupe.android.core.data.domain.SignInState
import dev.usetroupe.android.core.data.domain.UsageLevel
import dev.usetroupe.android.core.data.domain.UsageWindow
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.design.againWithPhoneClock
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AccountUsageStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SubagentProfile
import dev.usetroupe.android.core.model.SubagentSettings
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.clockTime
import dev.usetroupe.android.core.model.platform.defaultLocale
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.model.platform.formatted
import dev.usetroupe.android.core.model.platform.localTime
import dev.usetroupe.android.feature.settings.SettingsRow
import dev.usetroupe.android.feature.settings.accounts.AccountsCopy
import dev.usetroupe.android.feature.settings.accounts.AccountsList
import dev.usetroupe.android.feature.settings.accounts.ProjectAccountUi
import dev.usetroupe.android.feature.settings.accounts.ProviderAccountsUi
import dev.usetroupe.android.feature.settings.accounts.SettingsAccount
import dev.usetroupe.android.feature.settings.accounts.UsageLine
import dev.usetroupe.android.feature.settings.agents.AgentPlace
import dev.usetroupe.android.feature.settings.agents.AgentTask
import dev.usetroupe.android.feature.settings.agents.AgentsCopy
import dev.usetroupe.android.feature.settings.agents.SettingsAgent
import dev.usetroupe.android.feature.settings.agents.SignInCopy
import dev.usetroupe.android.feature.settings.subagents.SubagentKind
import dev.usetroupe.android.feature.settings.subagents.SubagentRules
import dev.usetroupe.android.feature.settings.subagents.SubagentsCopy
import dev.usetroupe.android.session.HostWorkspace
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.datetime.TimeZone

/** The time now and again each minute, and when the phone's clock setting changed, for a page that says when something is or was. */
internal fun everyMinute(clock: () -> Long): Flow<Long> = flow {
    while (true) {
        emit(clock())
        delay(60_000)
    }
}.againWithPhoneClock()

/** What the computer says of its agents, accounts and subagents, in the words of those pages. */
object AccountsMapping {
    /** An install that runs, or why the last one did not work, by agent. */
    data class Install(val running: Boolean, val refusal: String? = null)

    fun agents(
        entries: List<ComposerAgentEntry>,
        accounts: Map<AccountProvider, AccountsState>,
        installs: Map<String, Install> = emptyMap(),
    ): List<SettingsAgent> = entries.map { agent(it, accounts[AccountProvider.forConfig(it.configId)], installs[it.configId]) }

    private fun agent(entry: ComposerAgentEntry, state: AccountsState?, install: Install?): SettingsAgent {
        val base = SettingsAgent(
            id = entry.configId,
            name = entry.name,
            logo = ChatMapping.logo(entry),
            about = entry.description,
            version = entry.installedVersion ?: entry.version,
        )
        if (entry.status != AgentStatus.Ready) {
            val running = install?.running == true
            return base.copy(
                place = AgentPlace.NotInstalled,
                says = when {
                    running -> AgentsCopy.INSTALLING
                    install?.refusal != null -> install.refusal
                    else -> whyNot(entry)
                },
                warns = install?.refusal != null && !running,
                task = AgentTask.Install.takeIf { entry.status == AgentStatus.InstallRequired && !running },
            )
        }
        val accounts = (state as? AccountsState.Loaded)?.value
        val place = if (entry.stored || entry.installedVersion != null || accounts?.inUse == true) AgentPlace.InUse else AgentPlace.Available
        if (accounts == null) {
            val asking = state == AccountsState.NotLoaded
            return base.copy(place = place, says = AgentsCopy.READY.takeUnless { asking }, mayNeedSignIn = !asking)
        }
        val signIn = accounts.default?.signIn
        val signedOut = signIn == SignInState.SignedOut || signIn == SignInState.Expired
        val several = accounts.accounts.count { it.signIn == SignInState.SignedIn }.takeIf { it > 1 }
        return base.copy(
            place = place,
            says = when (signIn) {
                SignInState.SignedIn -> listOfNotNull(AgentsCopy.SIGNED_IN, several?.let { "$it accounts" }).joinToString(", ")
                SignInState.SignedOut -> AgentsCopy.SIGNED_OUT
                SignInState.Expired -> AgentsCopy.EXPIRED
                SignInState.Unknown, null -> AgentsCopy.READY
            },
            // Nobody misses the login of an agent nobody uses.
            warns = signedOut && place == AgentPlace.InUse,
            task = AgentTask.SignIn.takeIf { signedOut },
            hasAccounts = accounts.inUse,
        )
    }

    private fun whyNot(entry: ComposerAgentEntry): String? = when (entry.status) {
        AgentStatus.Ready, AgentStatus.InstallRequired -> null
        AgentStatus.NeedsRuntime -> when (entry.runtimeLauncher) {
            "npx" -> AgentsCopy.NEEDS_NODE
            "uvx" -> AgentsCopy.NEEDS_UV
            else -> AgentsCopy.NEEDS_RUNTIME
        }
        AgentStatus.ManualInstall -> AgentsCopy.MANUAL
        AgentStatus.Unavailable -> AgentsCopy.UNAVAILABLE
    }

    /** Each provider's accounts as they are known, and read again while this is collected. */
    fun accountStates(ws: HostWorkspace): Flow<Map<AccountProvider, AccountsState>> {
        val accounts = ws.accounts ?: return flowOf(AccountProvider.entries.associateWith { AccountsState.Unsupported })
        return channelFlow {
            for (provider in AccountProvider.entries) launch { accounts.load(provider) }
            combine(AccountProvider.entries.map { provider -> accounts.state(provider).map { provider to it } }) { it.toMap() }.collect { send(it) }
        }
    }

    /** "1 needs sign-in", and nothing while no agent in use asks for one. */
    val agentsRow: ComputerRowSource = { ws ->
        combine(ws.agentEntries, accountStates(ws)) { entries, accounts ->
            when (val count = agents(entries, accounts).count { it.warns }) {
                0 -> if (entries.isNotEmpty() && accounts.values.all { it == AccountsState.Unsupported || it is AccountsState.Loaded }) SettingsRow.Nothing else SettingsRow()
                1 -> SettingsRow("1 needs sign-in", needsYou = true)
                else -> SettingsRow("$count need sign-in", needsYou = true)
            }
        }.distinctUntilChanged()
    }

    /** How much of the accounts new chats use is used, by the fullest window. No row on a computer from before accounts. */
    val accountsRow: ComputerRowSource = { ws ->
        accountStates(ws).map { states ->
            if (states.values.all { it == AccountsState.Unsupported }) return@map null
            val now = epochMillis()
            val fullest = states.values.filterIsInstance<AccountsState.Loaded>()
                .mapNotNull { it.value.default?.fullest(now) }
                .maxByOrNull { it.percentUsed }
            when {
                fullest != null -> SettingsRow("${fullest.percentUsed.roundToInt()}% used", needsYou = fullest.level != UsageLevel.Normal)
                states.values.all(::usageIsRead) -> SettingsRow.Nothing
                else -> SettingsRow()
            }
        }.distinctUntilChanged()
    }

    /** The accounts come first and their usage after, so a list alone does not say that there is none. */
    private fun usageIsRead(state: AccountsState): Boolean = when (state) {
        AccountsState.Unsupported -> true
        is AccountsState.Loaded -> state.value.default.let { it == null || it.signIn == SignInState.SignedOut || it.usage != AccountUsageStatus.NotChecked }
        AccountsState.NotLoaded, is AccountsState.Failed -> false
    }

    fun accounts(
        states: Map<AccountProvider, AccountsState>,
        entries: List<ComposerAgentEntry>,
        nowMs: Long,
        zone: TimeZone = TimeZone.currentSystemDefault(),
        locale: Locale = defaultLocale(),
    ): AccountsList {
        val loaded = states.values.filterIsInstance<AccountsState.Loaded>().map { it.value }
        val asked = states.values.none { it == AccountsState.NotLoaded }
        return when {
            loaded.any { it.inUse } || (loaded.isNotEmpty() && asked) ->
                AccountsList.Ready(loaded.filter { it.inUse }.map { provider(it, entries, nowMs, zone, locale) })
            !asked || states.isEmpty() -> AccountsList.Loading
            states.values.all { it == AccountsState.Unsupported } -> AccountsList.TooOld
            else -> AccountsList.Failed
        }
    }

    private fun provider(shown: ProviderAccounts, entries: List<ComposerAgentEntry>, nowMs: Long, zone: TimeZone, locale: Locale) = ProviderAccountsUi(
        provider = shown.provider,
        logo = entries.firstOrNull { it.configId == shown.provider.configId }?.let(ChatMapping::logo),
        accounts = shown.accounts.map { account(it, nowMs, zone, locale) },
        switchesAtLimit = shown.autoSwitch.takeIf { shown.accounts.size > 1 || shown.autoSwitch },
    )

    private fun account(account: Account, nowMs: Long, zone: TimeZone, locale: Locale): SettingsAccount {
        val works = account.signIn == SignInState.SignedIn || account.signIn == SignInState.Unknown
        val login = when (account.signIn) {
            SignInState.SignedOut -> AccountsCopy.SIGNED_OUT
            SignInState.Expired -> AccountsCopy.EXPIRED
            SignInState.SignedIn, SignInState.Unknown -> account.plan?.let { AccountsCopy.PLAN.replace("{plan}", it) }
        }
        val parts = listOfNotNull(login, AccountsCopy.NEW_CHATS.takeIf { account.isDefault })
        return SettingsAccount(
            id = account.id.value,
            name = account.name,
            says = parts.joinToString(", ").replaceFirstChar(Char::uppercaseChar).ifEmpty { null },
            warns = !works,
            isDefault = account.isDefault,
            canUse = works,
            needsSignIn = !works,
            builtin = account.builtin,
            windows = if (works) account.windows.map { usage(it, nowMs, zone, locale) } else emptyList(),
            note = if (!works) null else if (account.windows.isEmpty()) whyNoWindows(account) else howOld(account, nowMs),
        )
    }

    /** The row of a project's page; null when there is nothing to choose. */
    fun projectAccount(
        shown: ProviderAccounts,
        project: ProjectId,
        nowMs: Long,
        zone: TimeZone = TimeZone.currentSystemDefault(),
        locale: Locale = defaultLocale(),
    ): ProjectAccountUi? {
        if (shown.accounts.size < 2) return null
        val accounts = shown.accounts.map { account(it, nowMs, zone, locale) }
        return ProjectAccountUi(shown.provider, accounts, accounts.firstOrNull { it.id == shown.ownAccountOf(project)?.id?.value })
    }

    /** Why a change to the accounts did not happen; null when it did. */
    fun refusal(result: AccountResult<*>): String? = when (result) {
        is AccountResult.Done -> null
        AccountResult.ViewOnly -> SignInCopy.VIEW_ONLY
        is AccountResult.SignedOut -> result.message
        is AccountResult.Failed -> if (result.code == null) AccountsCopy.NO_ANSWER else result.message ?: AccountsCopy.NOT_SAVED
    }

    /** "Updated 3h ago" under usage that is not from now: Antigravity's is only read when somebody asks. */
    private fun howOld(account: Account, nowMs: Long): String? =
        account.checkedAt?.takeIf { nowMs - it > OLD_USAGE_MS }?.let { AccountsCopy.UPDATED.replace("{ago}", ago(nowMs - it)) }

    private fun ago(ms: Long): String = when {
        ms < HOUR_MS -> "${ms / 60_000L}m ago"
        ms < 24 * HOUR_MS -> "${ms / HOUR_MS}h ago"
        else -> "${ms / (24 * HOUR_MS)}d ago"
    }

    private fun whyNoWindows(account: Account): String? = when (account.usage) {
        AccountUsageStatus.Unavailable -> account.message ?: AccountsCopy.NO_WINDOWS
        AccountUsageStatus.Error -> when (account.message) {
            null -> AccountsCopy.NOT_READ
            CLAUDE_NOT_SET_UP -> AccountsCopy.NOT_SET_UP.replace("{agent}", CLAUDE_AGENT)
            else -> account.message
        }
        AccountUsageStatus.NotChecked -> AccountsCopy.NOT_ASKED.takeIf { account.provider == AccountProvider.Antigravity }
        AccountUsageStatus.Ok, AccountUsageStatus.SignedOut -> null
    }

    private fun usage(window: UsageWindow, nowMs: Long, zone: TimeZone, locale: Locale): UsageLine {
        val used = "${window.percentUsed.roundToInt()}%"
        val resetsAt = window.resetsAt
        return when {
            // The window it counts is over, and the next one was not read yet.
            !window.openAt(nowMs) -> UsageLine(window.title, AccountsCopy.STARTED_AGAIN, used = 0f)
            else -> UsageLine(
                window.title,
                if (resetsAt == null) used else AccountsCopy.RESETS.replace("{used}", used).replace("{time}", resetTime(resetsAt, nowMs, zone, locale)),
                (window.percentUsed / 100).toFloat(),
                warns = window.level != UsageLevel.Normal,
            )
        }
    }

    /** "18:40" within a day, "Thu" within a week, "4 Jan" after that, in the phone's own way of writing them. */
    internal fun resetTime(at: Long, nowMs: Long, zone: TimeZone, locale: Locale): String {
        val time = localTime(at, zone)
        return when {
            at - nowMs < DAY_MS -> time.clockTime(PhoneClock.hours24.value, locale)
            at - nowMs < 7 * DAY_MS -> time.formatted("EEE", locale)
            else -> time.formatted("d MMM", locale)
        }
    }

    /** The computer's words when its Claude agent is not installed (`src-tauri/src/acp/claude_agent/usage.rs`); they name a package. */
    private const val CLAUDE_NOT_SET_UP = "Install Claude Agent ACP to read usage"
    private const val CLAUDE_AGENT = "Claude Code"

    private const val DAY_MS = 86_400_000L
    private const val OLD_USAGE_MS = 900_000L
    private const val HOUR_MS = 3_600_000L

    fun subagents(settings: SubagentSettings): SubagentRules =
        SubagentRules(
            on = settings.enabled,
            atOnce = settings.maxRunning,
            levels = settings.maxDepth,
            profiles = settings.profiles.map(::subagentKind),
            // `asks_less` (`src-tauri/src/web/ws/subagents.rs`) reads the saved kinds only.
            asksLess = settings.profiles.any { !it.implicit && ApprovalReach.asksLess(it) },
        )

    private fun subagentKind(profile: SubagentProfile): SubagentKind {
        val agent = profile.agentName ?: profile.agentId
        val name = if (profile.implicit) agent else profile.id
        val detail = listOfNotNull(
            agent.takeIf { it != name },
            profile.model,
            profile.mode,
            if (profile.asksFirst) SubagentsCopy.ASKS else SubagentsCopy.ASKS_NOT,
            SubagentsCopy.OFF.takeIf { !profile.enabled },
            SubagentsCopy.NOT_INSTALLED.takeIf { profile.agentName == null },
        )
        return SubagentKind(profile.id, name, detail.joinToString(", ").replaceFirstChar(Char::uppercaseChar))
    }

    /** "Up to 4" or "Off", as the last answer on this phone has it. */
    val subagentsRow: ComputerRowSource = { ws ->
        flow {
            val repository = ws.subagentSettings ?: return@flow emit(null)
            if (repository.read() == SetupResult.Unsupported) return@flow emit(null)
            emitAll(
                repository.settings.map { settings ->
                    SettingsRow(settings?.let { if (it.enabled) "Up to ${it.maxRunning}" else "Off" })
                },
            )
        }
    }
}
