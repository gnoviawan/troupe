package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.Account
import dev.usetroupe.android.core.data.domain.AccountResult
import dev.usetroupe.android.core.data.domain.AccountsRepository
import dev.usetroupe.android.core.data.domain.AgentSetup
import dev.usetroupe.android.core.data.domain.SetupResult
import dev.usetroupe.android.core.data.domain.SignInState
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AgentAuthMethod
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.AgentSignInNotice
import dev.usetroupe.android.core.model.signInMethods
import dev.usetroupe.android.feature.settings.agents.SignInCopy
import dev.usetroupe.android.feature.settings.agents.SignInEvent
import dev.usetroupe.android.feature.settings.agents.SignInStep
import dev.usetroupe.android.feature.settings.agents.SignInUi
import dev.usetroupe.android.feature.settings.agents.SignInWay
import dev.usetroupe.android.session.HostWorkspace
import java.net.URI
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Which login to sign in, on which computer. */
internal data class SignInTarget(
    val ws: HostWorkspace,
    val computer: String,
    val configId: String,
    /** The agent's name. */
    val agent: String,
    val account: AccountId? = null,
    /** Shown on the sheet; can be an email. */
    val accountName: String? = null,
) {
    val provider: AccountProvider? get() = AccountProvider.forConfig(configId)

    override fun toString(): String = "SignInTarget(configId=$configId, account=$account)"
}

/**
 * One sign-in at a time, from starting the agent to the working login. Whatever ends it, the agent
 * that was started for it is ended on the computer, and a link that was asked for is called off.
 */
internal class SignInModel(private val scope: CoroutineScope, private val onSignedIn: (SignInTarget) -> Unit) {
    private val _state = MutableStateFlow<SignInUi?>(null)
    val state: StateFlow<SignInUi?> = _state.asStateFlow()

    private var running: Job? = null
    private var target: SignInTarget? = null
    private var inbox = Channel<SignInEvent>(Channel.UNLIMITED)

    fun start(next: SignInTarget) {
        running?.cancel()
        target = next
        // A page still open for the last sign-in has nothing to say to this one.
        val events = Channel<SignInEvent>(Channel.UNLIMITED).also { inbox = it }
        _state.value = SignInUi(next.agent, next.computer, next.accountName)
        running = scope.launch {
            val accounts = next.ws.accounts
            val setup = next.ws.agentSetup
            when {
                next.provider == AccountProvider.Claude && accounts != null -> withLink(next, accounts, events)
                setup != null -> withAgent(next, setup, events)
                else -> fail(next.say(SignInCopy.TOO_OLD), canRetry = false)
            }
        }
    }

    fun close() {
        running?.cancel()
        running = null
        target = null
        _state.value = null
    }

    fun onEvent(event: SignInEvent) {
        when (event) {
            SignInEvent.Close -> close()
            SignInEvent.Retry -> target?.let(::start)
            is SignInEvent.Typed -> step { step ->
                when (step) {
                    is SignInStep.PasteCode -> step.copy(typed = event.text, error = null)
                    is SignInStep.PasteAddress -> step.copy(typed = event.text, error = null)
                    else -> step
                }
            }
            SignInEvent.Opened, SignInEvent.Send, is SignInEvent.Pick -> inbox.trySend(event)
        }
    }

    /** Claude: a page anywhere, then a code from it. */
    private suspend fun withLink(target: SignInTarget, accounts: AccountsRepository, events: Channel<SignInEvent>) {
        val account = target.account ?: AccountId(BUILT_IN)
        var open = true
        try {
            val link = when (val asked = accounts.startLinkSignIn(account)) {
                is AccountResult.Done -> asked.value
                else -> {
                    open = false
                    return fail(target.refusal(asked))
                }
            }
            step { SignInStep.PasteCode(link.url) }
            for (event in events) {
                val step = _state.value?.step as? SignInStep.PasteCode ?: return
                if (event != SignInEvent.Send) continue
                val code = step.typed.filterNot(Char::isWhitespace)
                if (code.isEmpty()) {
                    step { step.copy(error = SignInCopy.CODE_EMPTY) }
                    continue
                }
                step { step.copy(sending = true, error = null) }
                when (val result = accounts.finishLinkSignIn(account, code)) {
                    is AccountResult.Done -> {
                        open = false
                        return signedIn(target)
                    }
                    is AccountResult.Failed -> if (result.signInStillOpen) {
                        step { step.copy(error = if (result.code == "claude_login_busy") SignInCopy.CODE_BUSY else SignInCopy.CODE_SHORT) }
                    } else {
                        // The answer can get lost while the login was kept: `finishLinkSignIn` read the accounts again.
                        open = false
                        return if (result.code == null && accounts.loaded(AccountProvider.Claude)?.find(account).worksNow()) signedIn(target) else fail(target.refusal(result))
                    }
                    else -> {
                        open = false
                        return fail(target.refusal(result))
                    }
                }
            }
        } finally {
            if (open) withContext(NonCancellable) { accounts.cancelLinkSignIn(account) }
        }
    }

    /** Any other agent: it runs on the computer for as long as the sign-in takes. */
    private suspend fun withAgent(target: SignInTarget, setup: AgentSetup, events: Channel<SignInEvent>) {
        // Not cut short: an agent that started has to be ended too.
        val started = withContext(NonCancellable) { setup.start(target.configId, target.account) }
        val outcome = (started as? SetupResult.Done)?.value
        if (outcome == null) {
            currentCoroutineContext().ensureActive()
            return fail(target.refusal(started), canRetry = started is SetupResult.Failed && started.code != "agent_missing")
        }
        val agent = outcome.agentId
        try {
            currentCoroutineContext().ensureActive()
            if (outcome.hostAuthReady && target.account == null) return step { SignInStep.Done(target.say(SignInCopy.SIGNED_IN)) }
            val methods = outcome.signInMethods
            val ways = methods.filter { it.worksFromHere }.sortedByDescending { it.id == DEVICE_CODE }
            if (ways.isEmpty()) return fail(target.say(if (methods.isEmpty()) SignInCopy.ASKS_NOTHING else SignInCopy.ONLY_THERE), canRetry = false)
            val way = if (ways.size == 1) ways.single().id else pick(ways, events)
            step { SignInStep.Waiting }
            val result = coroutineScope {
                val asks = launch(start = CoroutineStart.UNDISPATCHED) { setup.notices(agent).collect(::show) }
                val answers = launch { answer(target, setup, agent, events) }
                setup.signIn(agent, way).also {
                    asks.cancel()
                    answers.cancel()
                }
            }
            when {
                result is SetupResult.Done -> signedIn(target)
                // An answer that got lost: the login itself says how it ended.
                result is SetupResult.Failed && result.code == null && target.nowWorks() -> signedIn(target)
                else -> fail(target.refusal(result))
            }
        } finally {
            withContext(NonCancellable) { setup.stop(agent) }
        }
    }

    private suspend fun pick(ways: List<AgentAuthMethod>, events: Channel<SignInEvent>): String {
        step { SignInStep.Choose(ways.map { SignInWay(it.id, it.name, it.description) }) }
        while (true) {
            val picked = (events.receive() as? SignInEvent.Pick)?.wayId
            if (picked != null && ways.any { it.id == picked }) return picked
        }
    }

    private var asked: String? = null

    private fun show(notice: AgentSignInNotice) = when (notice) {
        is AgentSignInNotice.OpenPage -> step { SignInStep.PasteAddress(notice.url, openedThere = notice.agentOpened) }
        is AgentSignInNotice.EnterCode -> {
            asked = notice.requestId
            val split = deviceCode(notice.message)
            step { SignInStep.EnterCode(notice.url, split?.first ?: notice.message, split?.second) }
        }
        is AgentSignInNotice.Settled -> step { if (it is SignInStep.EnterCode && notice.requestId == asked) SignInStep.Waiting else it }
    }

    private suspend fun answer(target: SignInTarget, setup: AgentSetup, agent: AgentId, events: Channel<SignInEvent>) {
        for (event in events) {
            val step = _state.value?.step
            if (event == SignInEvent.Opened && step is SignInStep.EnterCode && !step.opened) {
                step { step.copy(opened = true) }
                asked?.let { setup.goesToPage(agent, it) }
            }
            if (event == SignInEvent.Send && step is SignInStep.PasteAddress) sendBack(target, setup, agent, step)
        }
    }

    private suspend fun sendBack(target: SignInTarget, setup: AgentSetup, agent: AgentId, step: SignInStep.PasteAddress) {
        val address = step.typed.trim()
        if (!opensOnlyThere(address)) return step { step.copy(error = SignInCopy.ADDRESS_WRONG) }
        step { step.copy(sending = true, error = null) }
        val result = setup.sendBack(agent, address)
        step { now ->
            when {
                now !is SignInStep.PasteAddress -> now
                result == SetupResult.Done(true) -> SignInStep.Waiting
                result is SetupResult.Done -> now.copy(sending = false, error = target.say(SignInCopy.ADDRESS_REFUSED))
                else -> now.copy(sending = false, error = target.refusal(result))
            }
        }
    }

    private suspend fun signedIn(target: SignInTarget) {
        val provider = target.provider
        if (provider != null) {
            target.ws.accounts?.signedIn(provider)
            _state.value = null
        } else {
            target.ws.agentSetup?.signedIn(target.configId)
            step { SignInStep.Done(target.say(SignInCopy.SIGNED_IN)) }
        }
        onSignedIn(target)
    }

    private suspend fun SignInTarget.nowWorks(): Boolean {
        val accounts = ws.accounts ?: return false
        val provider = provider ?: return false
        accounts.load(provider, fresh = true)
        val shown = accounts.loaded(provider)
        return (if (account != null) shown?.find(account) else shown?.default).worksNow()
    }

    private fun fail(line: String, canRetry: Boolean = true) = step { SignInStep.Failed(line, canRetry) }

    private fun step(change: (SignInStep) -> SignInStep) {
        val shown = _state.value ?: return
        _state.value = shown.copy(step = change(shown.step))
    }

    companion object {
        /** `src/shared/types/claude-accounts.types.ts` `DEFAULT_CLAUDE_ACCOUNT_ID`. */
        const val BUILT_IN = "default"

        /** The way that needs nothing but a browser anywhere, so it goes first. */
        const val DEVICE_CODE = "chat-gpt-device-code"
    }
}

private fun Account?.worksNow(): Boolean = this?.signIn == SignInState.SignedIn

private fun SignInTarget.say(text: String): String = text.replace("{name}", agent).replace("{computer}", computer)

private fun SignInTarget.refusal(result: Any): String = when (result) {
    AccountResult.ViewOnly, SetupResult.ViewOnly, SetupResult.MayNotApprove -> SignInCopy.VIEW_ONLY
    SetupResult.Unsupported -> say(SignInCopy.TOO_OLD)
    is AccountResult.SignedOut -> result.message
    is AccountResult.Failed -> result.message?.takeIf { result.code != null } ?: SignInCopy.NO_ANSWER
    is SetupResult.Failed -> if (result.code == "agent_missing") say(SignInCopy.AGENT_MISSING) else result.message ?: SignInCopy.NO_ANSWER
    else -> SignInCopy.NO_ANSWER
}

/** The desktop's `splitSignInCode` (`SignInElicitationDialog.tsx`): "… enter this code: ABCD-1234". */
internal fun deviceCode(message: String): Pair<String, String>? {
    val (text, code) = DEVICE_CODE_AT_END.find(message)?.destructured ?: return null
    return (text to code).takeIf { code.count { it != '-' } >= 4 && code.any(Char::isDigit) }
}

private val DEVICE_CODE_AT_END = Regex("""^(.*\S)\s*:\s*([A-Z0-9]+(?:-[A-Z0-9]+)*)\s*$""", RegexOption.DOT_MATCHES_ALL)

/** An http(s) address of the computer itself; the host takes no other. */
internal fun opensOnlyThere(address: String): Boolean {
    val host = runCatching { URI(address) }.getOrNull()?.takeIf { it.scheme == "http" || it.scheme == "https" }?.host ?: return false
    return host == "localhost" || host.endsWith(".localhost") || host.startsWith("127.") || host == "[::1]"
}
