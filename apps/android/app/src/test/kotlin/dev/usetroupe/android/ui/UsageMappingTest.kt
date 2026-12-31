package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.Account
import dev.usetroupe.android.core.data.domain.AccountsState
import dev.usetroupe.android.core.data.domain.ChatLimit
import dev.usetroupe.android.core.data.domain.MoveResult
import dev.usetroupe.android.core.data.domain.ProviderAccounts
import dev.usetroupe.android.core.data.domain.SwitchAttempt
import dev.usetroupe.android.core.data.domain.SwitchState
import dev.usetroupe.android.core.data.domain.SwitchStep
import dev.usetroupe.android.core.data.domain.SwitchTarget
import dev.usetroupe.android.core.data.domain.TranscriptError
import dev.usetroupe.android.core.data.domain.UsageWindow
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.model.AccountEntry
import dev.usetroupe.android.core.model.AccountId
import dev.usetroupe.android.core.model.AccountProvider
import dev.usetroupe.android.core.model.AccountUsageEntry
import dev.usetroupe.android.core.model.AccountUsageStatus
import dev.usetroupe.android.core.model.AccountUsageWindow
import dev.usetroupe.android.core.model.AccountsSnapshot
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.AccountUse
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.LimitWay
import dev.usetroupe.android.feature.chat.composer.ModelPickerEvent
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.session.LinkState
import java.time.Instant
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** What an account and a usage limit say, and what the limit's button does. */
@OptIn(ExperimentalCoroutinesApi::class)
class UsageMappingTest {
    @get:Rule
    val main = MainDispatcherRule()

    /** A Thursday. */
    private val now = Instant.parse("2026-12-24T14:00:00Z").toEpochMilli()
    private val words = UsageWords(now, TimeZone.UTC, Locale.UK)
    private val work = AccountId("work")
    private val personal = AccountId("personal")

    private fun accounts(vararg usage: AccountUsageEntry, projects: Map<String, AccountId> = emptyMap(), workName: String = "Work", signedIn: Boolean = true) = ProviderAccounts(
        AccountProvider.Claude,
        AccountsSnapshot(
            listOf(AccountEntry(work, workName, builtin = true, signedIn = signedIn), AccountEntry(personal, "Personal", signedIn = true)),
            defaultAccountId = work,
            projectAccounts = projects,
        ),
        usage.associateBy { it.accountId },
    )

    private fun session(percent: Double, resets: String?) =
        AccountUsageEntry(work, AccountUsageStatus.Ok, windows = listOf(AccountUsageWindow("session", percent = percent, resetsAt = resets)))

    private fun row(accounts: ProviderAccounts) = words.use(AccountsState.Loaded(accounts), project = null)!!

    @Test
    fun anAccountSaysHowMuchIsUsedAndUntilWhen() {
        val use = row(accounts(session(71.0, "2026-12-24T18:40:00Z")))
        assertEquals("Work account", use.name)
        assertEquals("5-hour limit, 71% used, resets 18:40", use.words)
        assertEquals(0.71f, use.used)
        assertFalse(use.near)

        assertEquals("5-hour limit, 96% used, resets tomorrow 02:10", row(accounts(session(96.0, "2026-12-25T02:10:00Z"))).words)
        assertTrue(row(accounts(session(96.0, "2026-12-25T02:10:00Z"))).near)
        assertEquals("5-hour limit, 5% used, resets Mon 09:00", row(accounts(session(5.0, "2026-12-28T09:00:00Z"))).words)
        assertEquals("5-hour limit, 5% used, resets Jan 4", row(accounts(session(5.0, "2027-01-04T09:00:00Z"))).words)
        assertEquals("5-hour limit, 5% used", row(accounts(session(5.0, null))).words)
    }

    @Test
    fun aPhoneWithATwelveHourClockSaysResetsThatWay() {
        PhoneClock.set(hours24 = false)
        try {
            val use = UsageWords(now, TimeZone.UTC, Locale.US).use(AccountsState.Loaded(accounts(session(71.0, "2026-12-24T18:40:00Z"))), project = null)
            assertEquals("5-hour limit, 71% used, resets 6:40 PM", use?.words)
        } finally {
            PhoneClock.set(hours24 = true)
        }
    }

    @Test
    fun withoutANumberTheAccountSaysWhy() {
        assertEquals("How much is left is not known yet.", row(accounts()).words)
        assertEquals("How much is left could not be read.", row(accounts(AccountUsageEntry(work, AccountUsageStatus.Error))).words)
        assertEquals("This login has no limit to show.", row(accounts(AccountUsageEntry(work, AccountUsageStatus.Unavailable))).words)
        assertEquals("Signed out. Sign in again.", row(accounts(signedIn = false)).words)
        assertEquals("Started again. Nothing is used yet.", row(accounts(session(90.0, "2026-12-24T13:00:00Z"))).words)
        assertNull(row(accounts()).used)
    }

    @Test
    fun theNameIsTheOneOfTheProjectsAccount() {
        val own = AccountsState.Loaded(accounts(projects = mapOf("p-web" to personal)))
        assertEquals("Personal account", words.use(own, ProjectId("p-web"))?.name)
        assertEquals("Work account", words.use(own, ProjectId("p-api"))?.name)
        assertEquals("me@example.com", row(accounts(workName = "me@example.com")).name)
        assertEquals("Client account", row(accounts(workName = "Client account")).name)
        assertEquals("AccountUse", AccountUse("me@example.com", "x").toString().substringBefore('('))
        assertFalse("me@example.com" in AccountUse("me@example.com", "x").toString())
        assertFalse("me@example.com" in ComposerNotice.Limit("Claude limit reached", "The limit on me@example.com is used up.", LimitWay.Account("me@example.com")).toString())
    }

    @Test
    fun aRunningChatShowsTheAccountItsAgentIsOnAndElseWhoComesNext() {
        val two = AccountsState.Loaded(accounts(session(71.0, null)))
        assertEquals("Personal account", words.use(two, null, chat, runsOn = personal)?.name)
        assertEquals("5-hour limit, 71% used", words.use(two, null, chat, runsOn = work)?.words)
        assertEquals("For this chat's next start. 5-hour limit, 71% used", words.use(two, null, chat)?.words)
        assertEquals("an account that is gone tells nothing", "Work account", words.use(two, null, chat, runsOn = AccountId("gone"))?.name)

        val one = ProviderAccounts(AccountProvider.Claude, AccountsSnapshot(listOf(AccountEntry(work, "Work", signedIn = true)), work))
        assertEquals("there is no other", "How much is left is not known yet.", words.use(AccountsState.Loaded(one), null, chat)?.words)
    }

    @Test
    fun usageThatCouldNotBeReadAgainSaysSo() {
        fun old(resets: String) = words.use(both.find(work)!!.copy(windows = listOf(UsageWindow("5-hour limit", "5-hour", 71.0, Instant.parse(resets).toEpochMilli())), usage = AccountUsageStatus.Ok, usageIsOld = true))
        assertEquals("5-hour limit, 71% used when last read, resets 18:40", old("2026-12-24T18:40:00Z").words)
        assertEquals("nobody looked since it started again", "How much is left could not be read.", old("2026-12-24T13:00:00Z").words)
    }

    @Test
    fun aComputerWithoutAccountsShowsNoRow() {
        assertNull(words.use(null, null))
        assertNull(words.use(AccountsState.Unsupported, null))
        assertNull(words.use(AccountsState.Failed("offline"), null))
        assertEquals("Reading how much is left…", words.use(AccountsState.NotLoaded, null)?.words)
    }

    private val both = accounts()
    private val limit = ChatLimit(
        provider = AccountProvider.Claude,
        account = both.find(work),
        window = "5-hour",
        resetsAt = Instant.parse("2026-12-24T18:40:00Z").toEpochMilli(),
        alternatives = listOf(both.find(personal)!!),
        prompt = "m1",
    )

    private fun card(limit: ChatLimit?, error: TranscriptError? = null, movingTo: String? = null, answer: LimitAnswer? = null) =
        words.limit(limit, error, agentName = "Claude Code", movingTo = movingTo, busy = false, answer = answer)

    @Test
    fun aLimitNamesItsAccountItsResetAndTheWayOn() {
        assertEquals(
            ComposerNotice.Limit("Claude limit reached", "The 5-hour limit on Work resets at 18:40. The task is saved.", LimitWay.Account("Personal")),
            card(limit),
        )
        val weekly = limit.copy(window = "weekly", resetsAt = Instant.parse("2026-12-28T09:00:00Z").toEpochMilli(), account = null, alternatives = emptyList())
        assertEquals(ComposerNotice.Limit("Claude limit reached", "The weekly limit resets on Monday at 09:00. The task is saved.", way = null), card(weekly))
        assertEquals("The limit on Work resets tomorrow at 02:10. The task is saved.", card(limit.copy(window = null, resetsAt = Instant.parse("2026-12-25T02:10:00Z").toEpochMilli()))?.text)
        assertEquals("The 5-hour limit on Work resets on January 4. The task is saved.", card(limit.copy(resetsAt = Instant.parse("2027-01-04T02:10:00Z").toEpochMilli()))?.text)
    }

    @Test
    fun aLimitThatIsOverIsTriedAgainAndAnUnknownOneToo() {
        val over = card(limit.copy(resetsAt = now - 1))!!
        assertEquals("The 5-hour limit on Work is over. You can go on.", over.text)
        assertEquals(LimitWay.Retry, over.way)
        assertEquals(LimitWay.Retry, card(limit.copy(roomAgain = true))?.way)
        val unknown = card(limit.copy(resetsAt = null, alternatives = emptyList()))!!
        assertEquals("The 5-hour limit on Work is used up. The task is saved.", unknown.text)
        assertEquals(LimitWay.Retry, unknown.way)
        assertEquals(
            "The 5-hour limit on Work is used up. The computer goes on by itself at 18:42.",
            card(limit.copy(resumeAt = Instant.parse("2026-12-24T18:42:00Z").toEpochMilli()))?.text,
        )
    }

    @Test
    fun aLimitTheAccountsDoNotKnowYetSaysTheAgentsWords() {
        val quota = TranscriptError("You've hit your limit", providerCode = "provider_session_limit")
        assertEquals(ComposerNotice.Limit("Claude Code limit reached", "You've hit your limit", LimitWay.Retry), card(null, quota))
        assertNull(card(null, TranscriptError("Overloaded", providerCode = "provider_overloaded")))
        assertNull(card(null))
    }

    @Test
    fun anAgentWithoutAccountsKeepsItsOwnWords() {
        val alone = ChatLimit(provider = null, account = null, window = null, resetsAt = null)
        val said = TranscriptError("You've hit your limit, resets 3pm", providerCode = "provider_quota_exceeded")
        assertEquals(ComposerNotice.Limit("Claude Code limit reached", "You've hit your limit, resets 3pm", LimitWay.Retry), card(alone, said))
        assertEquals("The limit is used up. The task is saved.", card(alone)?.text)
        assertEquals("a known reset is said in our words", "The 5-hour limit on Work resets at 18:40. The task is saved.", card(limit, said)?.text)
    }

    private fun after(result: MoveResult): ComposerNotice.Limit {
        val to: Account = both.find(personal)!!
        return card(limit, answer = words.answer(result, limit, to))!!
    }

    @Test
    fun everyEndOfAMoveSaysWhatIsTrueAndWhatToDo() {
        assertEquals(LimitWay.Moving("Personal"), card(limit, movingTo = "Personal")?.way)
        assertEquals("until the agent is heard", LimitWay.Moving("Personal"), after(MoveResult.Moved(both.find(personal)!!)).way)

        val elsewhere = after(MoveResult.MovedElsewhere(both.find(personal)))
        assertEquals("This chat is on Personal already. Open it again there to go on.", elsewhere.text)
        assertEquals(LimitWay.Reopen, elsewhere.way)

        val half = after(MoveResult.Failed("The agent did not start."))
        assertEquals("The move to Personal stopped half way. The agent did not start.", half.text)
        assertEquals(LimitWay.Account("Personal"), half.way)
        assertEquals("The move to Personal stopped half way. You can try again.", after(MoveResult.Failed(null)).text)
        val never = after(MoveResult.Failed("The accounts could not be read.", started = false))
        assertEquals("The chat did not move to Personal. The accounts could not be read.", never.text)
        assertEquals(LimitWay.Account("Personal"), never.way)
        val signedOut = MoveResult.SignedOut("me@example.com is signed out")
        assertEquals("Personal was signed out. Sign in to it, then go on.", after(signedOut).text)
        assertEquals("the account list may still offer it", LimitWay.Account("Personal"), after(signedOut).way)
        val nobodyLeft = limit.copy(alternatives = emptyList())
        assertEquals(LimitWay.SignIn, card(nobodyLeft, answer = words.answer(signedOut, limit, both.find(personal)!!))?.way)
        assertEquals("This phone may only look, so it cannot move the chat.", after(MoveResult.ViewOnly).text)

        val next = card(limit.copy(prompt = "m2"), answer = words.answer(MoveResult.Failed(null), limit, both.find(personal)!!))!!
        assertEquals("the next stop starts over", "The 5-hour limit on Work resets at 18:40. The task is saved.", next.text)
    }

    // ---- the chat ---------------------------------------------------------------------------

    private val chat = SessionId("c1")
    private val later = limit.copy(resetsAt = Fixtures.NOW + 3_600_000)

    private fun TestScope.open(ws: FakeWorkspace, clock: () -> Long = { Fixtures.NOW }, sessions: FakeSessions = FakeSessions(ws)): ChatViewModel {
        val vm = ChatViewModel(sessions, InMemoryLastPlaceStore(), clock = clock, compute = main.dispatcher, computerName = flowOf("Studio"), mediaLoader = mediaOf(sessions))
        backgroundScope.launch { vm.composer.collect {} }
        vm.show("c1")
        runCurrent()
        return vm
    }

    private val ChatViewModel.limit get() = composer.value.notice as? ComposerNotice.Limit

    private fun stopped() = FakeWorkspace().apply {
        live("c1")
        limits.value = mapOf(chat to later)
    }

    @Test
    fun theCardMovesTheChatWithTheNewestLimit() = runTest(main.dispatcher) {
        val ws = stopped()
        val answer = CompletableDeferred<MoveResult>()
        ws.moveResult = { _, _ -> answer.await() }
        val vm = open(ws)
        assertEquals(LimitWay.Account("Personal"), vm.limit?.way)

        val newest = later.copy(window = "weekly")
        ws.limits.value = mapOf(chat to newest)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertEquals(listOf(newest to personal), ws.moves)
        assertTrue(vm.limit?.way is LimitWay.Moving)

        answer.complete(MoveResult.Failed("The agent did not start."))
        runCurrent()
        assertEquals("The move to Personal stopped half way. The agent did not start.", vm.limit?.text)
        assertEquals(LimitWay.Account("Personal"), vm.limit?.way)

        ws.moveResult = { limit, _ -> MoveResult.Moved(limit.alternatives.first()) }
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertEquals(LimitWay.Moving("Personal"), vm.limit?.way)
        ws.limits.value = emptyMap()
        runCurrent()
        assertNull("the agent goes on", vm.composer.value.notice)
    }

    @Test
    fun theWordsAboutMissingRightsGoWhenTheRightsCome() = runTest(main.dispatcher) {
        val ws = stopped().apply { moveResult = { _, _ -> MoveResult.ViewOnly } }
        val sessions = FakeSessions(ws)
        val vm = open(ws, sessions = sessions)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertEquals("This phone may only look, so it cannot move the chat.", vm.limit?.text)

        sessions.setLink(LinkState.Connected(write = false))
        runCurrent()
        assertEquals("This phone may only look, so it cannot move the chat.", vm.limit?.text)
        sessions.setLink(LinkState.Connected(write = true))
        runCurrent()
        assertTrue(vm.limit!!.text, vm.limit!!.text.startsWith("The 5-hour limit on Work resets"))
    }

    @Test
    fun theWordsAboutASignInGoWhenItIsDone() = runTest(main.dispatcher) {
        fun signedIn(it: Boolean) = AccountsState.Loaded(
            ProviderAccounts(
                AccountProvider.Claude,
                AccountsSnapshot(listOf(AccountEntry(work, "Work", builtin = true, signedIn = true), AccountEntry(personal, "Personal", signedIn = it)), work),
            ),
        )
        val ws = stopped().apply { moveResult = { _, _ -> MoveResult.SignedOut("Personal is not signed in.") } }
        ws.accountState(AccountProvider.Claude).value = signedIn(true)
        val vm = open(ws)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertEquals("the list can be behind", "Personal was signed out. Sign in to it, then go on.", vm.limit?.text)

        ws.accountState(AccountProvider.Claude).value = signedIn(false)
        runCurrent()
        assertEquals("Personal was signed out. Sign in to it, then go on.", vm.limit?.text)
        ws.accountState(AccountProvider.Claude).value = signedIn(true)
        runCurrent()
        assertTrue(vm.limit!!.text, vm.limit!!.text.startsWith("The 5-hour limit on Work resets"))
        assertEquals(LimitWay.Account("Personal"), vm.limit?.way)
    }

    @Test
    fun openAgainSaysThatTheChatIsOpenWhenItsAgentRunsAlready() = runTest(main.dispatcher) {
        val ws = stopped().apply { moveResult = { limit, _ -> MoveResult.MovedElsewhere(limit.alternatives.first()) } }
        val vm = open(ws)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertEquals(LimitWay.Reopen, vm.limit?.way)

        vm.onComposer(ComposerEvent.ResumeChat)
        runCurrent()
        assertEquals("The chat is open. Try again to go on.", vm.limit?.text)
        assertEquals(LimitWay.Retry, vm.limit?.way)
    }

    @Test
    fun aChatThatRestartsForConnectorsCannotMove() = runTest(main.dispatcher) {
        val ws = stopped().apply { restartingChats.value = setOf(chat) }
        val vm = open(ws)
        assertEquals(true, vm.limit?.busy)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertTrue(ws.moves.isEmpty())
        ws.restartingChats.value = emptySet()
        runCurrent()
        assertEquals(false, vm.limit?.busy)
    }

    @Test
    fun aChatOnItsWayToAnotherAgentCannotMove() = runTest(main.dispatcher) {
        val ws = stopped()
        val vm = open(ws)
        ws.switchFlow("c1").value = SwitchState.Running(
            SwitchTarget("codex", "Codex"),
            SwitchAttempt(CommandId("1"), CommandId("2"), CommandId("3"), CommandId("4"), TurnId("5")),
            SwitchStep.Spawning,
        )
        runCurrent()
        assertEquals(true, vm.limit?.busy)
        vm.onComposer(ComposerEvent.GoOn)
        runCurrent()
        assertTrue(ws.moves.isEmpty())
    }

    @Test
    fun theCardSaysWhenTheResetPasses() = runTest(main.dispatcher) {
        var time = Fixtures.NOW
        val vm = open(stopped(), clock = { time })
        assertEquals(LimitWay.Account("Personal"), vm.limit?.way)
        time += 3_600_000
        testScheduler.advanceTimeBy(3_600_001)
        runCurrent()
        assertEquals("The 5-hour limit on Work is over. You can go on.", vm.limit?.text)
        assertEquals(LimitWay.Retry, vm.limit?.way)
    }

    @Test
    fun openingTheSheetReadsTheAccounts() = runTest(main.dispatcher) {
        val ws = FakeWorkspace().apply { live("c1") }
        ws.accountState(AccountProvider.Claude).value = AccountsState.NotLoaded
        val vm = open(ws)
        assertTrue(ws.accountReads.isEmpty())
        vm.onComposer(ComposerEvent.Picker(ModelPickerEvent.Open))
        runCurrent()
        assertEquals(listOf(AccountProvider.Claude), ws.accountReads)
        ws.accountState(AccountProvider.Claude).value = AccountsState.Loaded(both)
        runCurrent()
        assertEquals("Work account", vm.composer.value.picker.account?.name)
        assertEquals("Studio", vm.composer.value.picker.computer)
        ws.accountsInUse.value = mapOf(chat to personal)
        runCurrent()
        assertEquals("the one the agent runs on", "Personal account", vm.composer.value.picker.account?.name)

        val navs = mutableListOf<ChatNav>()
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.onComposer(ComposerEvent.Picker(ModelPickerEvent.OpenAccounts))
        vm.onComposer(ComposerEvent.Picker(ModelPickerEvent.OpenAgents))
        runCurrent()
        assertEquals(listOf(ChatNav.Accounts, ChatNav.Agents), navs)
        assertEquals(false, vm.composer.value.picker.sheetOpen)
    }
}
