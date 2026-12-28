package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.Account
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.ChatLimit
import dev.usetroupe.android.core.data.domain.MoveResult
import dev.usetroupe.android.core.data.domain.ProviderAccounts
import dev.usetroupe.android.core.data.domain.SignInState
import dev.usetroupe.android.core.data.domain.TranscriptError
import dev.usetroupe.android.core.data.domain.UsageLevel
import dev.usetroupe.android.core.data.domain.UsageWindow
import dev.usetroupe.android.core.data.domain.isUsageLimit
import dev.usetroupe.android.core.design.clockTime
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountUsageStatus
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.chat.composer.AccountUse
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.LimitWay
import java.time.Instant
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt

/** What came of going on with another account, for the stop at the message [prompt]. */
internal data class LimitAnswer(
    val prompt: String?,
    /** In place of the sentence about the limit; null keeps that one. */
    val text: String?,
    /** In place of the way on the accounts offer; null keeps that one. */
    val way: LimitWay? = null,
    /** The last way on: when no account is left to offer. */
    val otherwise: LimitWay? = null,
    /** What it takes to go on after all; the words go once it is there. */
    val needs: Need? = null,
) {
    sealed interface Need {
        /** This phone may change things. */
        data object Rights : Need

        /** [account] is signed in. */
        data class SignIn(val account: AccountId) : Need
    }

    override fun toString(): String = "LimitAnswer(way=$way)"
}

/** An account and a usage limit in words. They name an account, so nothing here is logged. */
internal class UsageWords(
    private val nowMs: Long,
    private val zone: ZoneId = ZoneId.systemDefault(),
    private val locale: Locale = Locale.getDefault(),
) {
    /**
     * The account row of the model sheet for a chat or, with [chat] null, for the next one in [project].
     * A chat uses the account its agent [runsOn] until it is opened again, whatever was chosen since.
     */
    fun use(state: AccountsState?, project: ProjectId?, chat: SessionId? = null, runsOn: AccountId? = null): AccountUse? = when (state) {
        AccountsState.NotLoaded -> AccountUse("Account", "Reading how much is left…")
        is AccountsState.Loaded -> state.value.takeIf { it.inUse }?.let { use(it, project, chat, runsOn) }
        is AccountsState.Failed, AccountsState.Unsupported, null -> null
    }

    private fun use(accounts: ProviderAccounts, project: ProjectId?, chat: SessionId?, runsOn: AccountId?): AccountUse? {
        accounts.find(runsOn)?.let { return use(it) }
        val next = accounts.accountFor(project, chat)?.let(::use) ?: return null
        return if (chat == null || accounts.accounts.size == 1) next else next.copy(words = "For this chat's next start. ${next.words}")
    }

    fun use(account: Account): AccountUse {
        val window = account.fullest(nowMs)
        val name = account.name.let { if ('@' in it || it.endsWith("account", ignoreCase = true)) it else "$it account" }
        return when {
            account.signIn == SignInState.SignedOut || account.signIn == SignInState.Expired -> AccountUse(name, "Signed out. Sign in again.")
            window != null -> AccountUse(name, use(window, account.usageIsOld), (window.percentUsed / 100).toFloat(), near = window.level != UsageLevel.Normal)
            account.windows.isNotEmpty() && !account.usageIsOld -> AccountUse(name, "Started again. Nothing is used yet.")
            account.usage == AccountUsageStatus.Unavailable -> AccountUse(name, "This login has no limit to show.")
            account.usage == AccountUsageStatus.Error || account.usageIsOld -> AccountUse(name, "How much is left could not be read.")
            else -> AccountUse(name, "How much is left is not known yet.")
        }
    }

    private fun use(window: UsageWindow, old: Boolean): String =
        "${window.title}, ${window.percentUsed.roundToInt()}% used${if (old) " when last read" else ""}" + window.resetsAt?.let { ", resets ${short(it)}" }.orEmpty()

    /**
     * The card of a chat that stands at [limit]. Without one, but with the [error] of a limit, the
     * accounts are still being read and the agent's own words have to do.
     */
    fun limit(limit: ChatLimit?, error: TranscriptError?, agentName: String, movingTo: String?, busy: Boolean, answer: LimitAnswer?): ComposerNotice.Limit? {
        if (limit == null) {
            return error?.takeIf(::isUsageLimit)?.let { ComposerNotice.Limit("$agentName limit reached", it.message, LimitWay.Retry, busy) }
        }
        val said = answer?.takeIf { it.prompt == limit.prompt }
        return ComposerNotice.Limit(
            title = "${limit.provider?.label ?: agentName} limit reached",
            text = said?.text ?: ownWords(limit, error) ?: sentence(limit),
            way = movingTo?.let(LimitWay::Moving) ?: said?.way ?: wayOn(limit, tried = said != null) ?: said?.otherwise,
            busy = busy,
        )
    }

    /** Without an account and a reset, what the agent said is all there is: it may name the time. */
    private fun ownWords(limit: ChatLimit, error: TranscriptError?): String? =
        error?.takeIf { isUsageLimit(it) && limit.account == null && limit.resetsAt == null && limit.resumeAt == null && !limit.over(nowMs) }
            ?.message?.ifBlank { null }

    /** A move that stopped half way goes on where it was, also when the first account has room again. */
    private fun wayOn(limit: ChatLimit, tried: Boolean): LimitWay? {
        val other = limit.alternatives.firstOrNull()?.let { LimitWay.Account(it.name) }
        val again = LimitWay.Retry.takeIf { limit.over(nowMs) || limit.resetsAt == null }
        return if (tried) other ?: again else again.takeIf { limit.over(nowMs) } ?: other ?: again
    }

    private fun sentence(limit: ChatLimit): String {
        val what = "The ${limit.window?.let { "$it " }.orEmpty()}limit${limit.account?.let { " on ${it.name}" }.orEmpty()}"
        val resets = limit.resetsAt
        val sendsItself = limit.resumeAt
        return when {
            limit.over(nowMs) -> "$what is over. You can go on."
            sendsItself != null -> "$what is used up. The computer goes on by itself ${at(sendsItself)}."
            resets != null -> "$what resets ${at(resets)}. The task is saved."
            else -> "$what is used up. The task is saved."
        }
    }

    /** What the card says after a move to [to], the button's account. */
    fun answer(result: MoveResult, limit: ChatLimit, to: Account): LimitAnswer = when (result) {
        // The agent goes on, and its turn takes the card away.
        is MoveResult.Moved -> LimitAnswer(limit.prompt, null, LimitWay.Moving(to.name))
        is MoveResult.MovedElsewhere ->
            LimitAnswer(limit.prompt, "This chat is on ${result.account?.name ?: "another account"} already. Open it again there to go on.", LimitWay.Reopen)
        MoveResult.ViewOnly -> LimitAnswer(limit.prompt, "This phone may only look, so it cannot move the chat.", needs = LimitAnswer.Need.Rights)
        is MoveResult.SignedOut ->
            LimitAnswer(limit.prompt, "${to.name} was signed out. Sign in to it, then go on.", otherwise = LimitWay.SignIn, needs = LimitAnswer.Need.SignIn(to.id))
        is MoveResult.Failed -> {
            val what = if (result.started) "The move to ${to.name} stopped half way." else "The chat did not move to ${to.name}."
            LimitAnswer(limit.prompt, "$what ${result.message ?: "You can try again."}")
        }
    }

    /** "18:40", "tomorrow 02:10", "Thu 09:00", "Jan 4". */
    private fun short(at: Long): String = day(at) { time, days ->
        when {
            days == 0L -> clock(time)
            days == 1L -> "tomorrow ${clock(time)}"
            days in 2L..6L -> "${WEEKDAY.format(time)} ${clock(time)}"
            else -> DATE.format(time)
        }
    }

    /** "at 18:40", "tomorrow at 02:10", "on Thursday at 09:00", "on January 4". */
    private fun at(at: Long): String = day(at) { time, days ->
        when {
            days == 0L -> "at ${clock(time)}"
            days == 1L -> "tomorrow at ${clock(time)}"
            days in 2L..6L -> "on ${LONG_WEEKDAY.format(time)} at ${clock(time)}"
            else -> "on ${LONG_DATE.format(time)}"
        }
    }

    private fun day(at: Long, words: (ZonedDateTime, Long) -> String): String {
        val time = Instant.ofEpochMilli(at).atZone(zone)
        return words(time, time.toLocalDate().toEpochDay() - Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate().toEpochDay())
    }

    private fun clock(time: ZonedDateTime): String = clockTime(time, locale)

    private companion object {
        val WEEKDAY: DateTimeFormatter = DateTimeFormatter.ofPattern("EEE", Locale.ENGLISH)
        val LONG_WEEKDAY: DateTimeFormatter = DateTimeFormatter.ofPattern("EEEE", Locale.ENGLISH)
        val DATE: DateTimeFormatter = DateTimeFormatter.ofPattern("MMM d", Locale.ENGLISH)
        val LONG_DATE: DateTimeFormatter = DateTimeFormatter.ofPattern("MMMM d", Locale.ENGLISH)
    }
}
