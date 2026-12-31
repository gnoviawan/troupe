package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.connectors.InstallAnswerResult
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.ElicitationAsk
import dev.usetroupe.android.core.data.domain.ElicitationCard
import dev.usetroupe.android.core.data.domain.ElicitationReply
import dev.usetroupe.android.core.data.domain.ElicitationResult
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.InstallCardReview
import dev.usetroupe.android.core.data.domain.InstallEnded
import dev.usetroupe.android.core.data.domain.KnownSettings
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PermissionResult
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.QuestionResult
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.core.model.InstallNextStep
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.ElicitationEvent
import dev.usetroupe.android.feature.chat.composer.InstallEvent
import dev.usetroupe.android.feature.chat.composer.InstallStep
import dev.usetroupe.android.feature.chat.composer.PermissionAnswer
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.composer.SendMode
import dev.usetroupe.android.feature.chat.composer.canAnswer
import dev.usetroupe.android.feature.projects.shell.ChatHeaderStatus
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** What a request of the agent gets from this phone: your own words, an answer that fails late, an install. */
@OptIn(ExperimentalCoroutinesApi::class)
class AnsweringInTheChatTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val chat = SessionId("c1")
    private val agent = AgentId("agent-1")
    private val ws = FakeWorkspace()

    private fun TestScope.open(compute: CoroutineDispatcher = main.dispatcher): ChatViewModel {
        val vm = ChatViewModel(FakeSessions(ws), InMemoryLastPlaceStore(), compute = compute, computerName = flowOf("Studio"), mediaLoader = mediaOf())
        backgroundScope.launch { vm.composer.collect {} }
        backgroundScope.launch { vm.status.collect {} }
        vm.show("c1")
        runCurrent()
        return vm
    }

    private fun model(change: TranscriptModel.() -> TranscriptModel) {
        ws.transcriptOf("c1").value = ws.transcriptOf("c1").value.change()
    }

    private fun running() {
        (ws.prompt(chat) as MutableStateFlow<PromptState>).value = PromptState(running = true)
    }

    private fun permission(vararg options: Pair<String, String>) = PermissionCard(
        requestId = "req-1",
        sessionId = chat,
        agentId = agent,
        title = "rm -rf dist",
        kind = ToolKind.Execute,
        toolCallId = "tool-1",
        options = options.map { (kind, id) -> PermissionOption(optionId = id, name = kind, kind = PermissionOptionKind(kind)) },
    )

    private fun TestScope.say(vm: ChatViewModel, words: String) {
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft(words)))
        runCurrent()
        assertEquals(SendMode.Send, vm.composer.value.sendMode)
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
    }

    @Test
    fun wordsUnderACommandRefuseItAndThenGoOutAsAMessage() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        val card = permission("allow_once" to "yes", "reject_once" to "no")
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card)) }
        val vm = open()
        ws.replies = CompletableDeferred()
        say(vm, "Only check the pages I changed")
        assertEquals("Send turns until the computer has the no", SendMode.Sending, vm.composer.value.sendMode)
        assertTrue(ws.submitted.isEmpty())
        vm.onComposer(ComposerEvent.Send)
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals(listOf<Pair<String, String?>>("req-1" to "no"), ws.answers)
        assertEquals(listOf("Only check the pages I changed"), ws.submitted.map { it.third })
        assertTrue(vm.composer.value.draft.isBlank)
    }

    @Test
    fun wordsThatSteerRefuseTheRequestFirstAndThenGoIntoTheTurnOnce() = runTest(main.dispatcher) {
        ws.live("c1")
        ws.steerable.value = true
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes", "reject_once" to "no"))) }
        val vm = open()
        assertTrue(vm.composer.value.canSteer)
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep the old API")))
        runCurrent()
        vm.onComposer(ComposerEvent.Steer)
        runCurrent()
        assertTrue("the no comes first", ws.steers.isEmpty())
        vm.onComposer(ComposerEvent.Steer)
        vm.onComposer(ComposerEvent.Send)
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals(listOf<Pair<String, String?>>("req-1" to "no"), ws.answers)
        assertEquals(listOf("Keep the old API" to null), ws.steers)
        assertTrue("not in the queue as well", ws.submitted.isEmpty())
        assertTrue(vm.composer.value.draft.isBlank)
    }

    @Test
    fun wordsThatSteerWaitBehindAnAllowAndStayWhenTheRequestWasAnsweredElsewhere() = runTest(main.dispatcher) {
        ws.live("c1")
        ws.steerable.value = true
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes", "reject_once" to "no"))) }
        val vm = open()
        ws.permissionResult = PermissionResult.AlreadyResolved
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "yes"))
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep the old API")))
        runCurrent()
        vm.onComposer(ComposerEvent.Steer)
        runCurrent()
        assertEquals("words cannot overtake an Allow", listOf<Pair<String, String?>>("req-1" to "yes"), ws.answers)
        ws.replies?.complete(Unit)
        runCurrent()
        vm.onComposer(ComposerEvent.Steer)
        runCurrent()
        assertTrue(ws.steers.isEmpty() && ws.submitted.isEmpty())
        assertEquals("Keep the old API", vm.composer.value.draft.text)
        assertEquals("Already answered", (vm.composer.value.notice as ComposerNotice.TurnError).title)
    }

    @Test
    fun wordsThatSteerGoOutTheNormalWayWhenTheTurnEndedWithTheNo() = runTest(main.dispatcher) {
        ws.live("c1")
        ws.steerable.value = true
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("reject_once" to "no"))) }
        val vm = open()
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Keep the old API")))
        runCurrent()
        vm.onComposer(ComposerEvent.Steer)
        runCurrent()
        ws.promptFlow("c1").value = PromptState()
        ws.replies?.complete(Unit)
        runCurrent()
        assertTrue(ws.steers.isEmpty())
        assertEquals(listOf("Keep the old API"), ws.submitted.map { it.third })
    }

    @Test
    fun aRefusalTheComputerDidNotGetKeepsTheWords() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        ws.permissionResult = PermissionResult.Failed(null, "timeout")
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes"))) }
        val vm = open()
        say(vm, "Do something else")
        assertEquals("no way to say no but to cancel it", listOf<Pair<String, String?>>("req-1" to null), ws.answers)
        assertTrue(ws.submitted.isEmpty())
        assertEquals("Do something else", vm.composer.value.draft.text)
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).message)
    }

    @Test
    fun wordsAfterAnAllowOnTheComputerStayInTheField() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes", "reject_once" to "no"))) }
        val vm = open()
        ws.permissionResult = PermissionResult.AlreadyResolved
        ws.replies = CompletableDeferred()
        say(vm, "Do something else")
        model { copy(items = items.filterNot { it is TranscriptItem.Permission }) }
        ws.replies?.complete(Unit)
        runCurrent()
        assertTrue(ws.submitted.isEmpty())
        assertEquals("Do something else", vm.composer.value.draft.text)
        val notice = vm.composer.value.notice as ComposerNotice.TurnError
        assertEquals("Already answered", notice.title)
        assertEquals("Another device answered it, or the agent stopped waiting for it. Your words were not sent.", notice.message)
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals("now they are a message like any other", listOf("Do something else"), ws.submitted.map { it.third })
    }

    @Test
    fun wordsAfterAnInstallAnotherDeviceAnsweredStayInTheField() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        ws.installResult = InstallAnswerResult.AlreadyAnswered
        say(vm, "Look in the docs instead")
        assertTrue(ws.submitted.isEmpty())
        assertEquals("Look in the docs instead", vm.composer.value.draft.text)
        assertEquals("Already answered", (vm.composer.value.notice as ComposerNotice.TurnError).title)
    }

    @Test
    fun wordsNeverRefuseForGood() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        val card = permission("allow_once" to "yes", "reject_always" to "never")
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card)) }
        val vm = open()
        say(vm, "Do something else")
        assertEquals(listOf<Pair<String, String?>>("req-1" to null), ws.answers)
    }

    /** The host says that a request is gone before it answers the one who ended it. */
    @Test
    fun aSecondTapAfterTheRequestLeftSendsTheWordsOnce() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("reject_once" to "no"))) }
        val vm = open()
        ws.replies = CompletableDeferred()
        say(vm, "Do something else")
        model { copy(items = items.filterNot { it is TranscriptItem.Permission }) }
        runCurrent()
        assertEquals(SendMode.Sending, vm.composer.value.sendMode)
        vm.onComposer(ComposerEvent.Send)
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals(listOf("Do something else"), ws.submitted.map { it.third })
    }

    @Test
    fun wordsThatWereNotSentComeBackToTheChatThatWasLeft() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("reject_once" to "no"))) }
        val vm = open()
        ws.permissionResult = PermissionResult.Failed(null, "timeout")
        ws.replies = CompletableDeferred()
        say(vm, "Do something else")
        vm.show("c2")
        runCurrent()
        ws.replies?.complete(Unit)
        runCurrent()
        assertTrue("another chat is on the screen", vm.composer.value.draft.isBlank)
        vm.show("c1")
        runCurrent()
        assertEquals("Do something else", vm.composer.value.draft.text)
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).message)
    }

    @Test
    fun wordsThatWereNotSentComeBackAlsoWhenTheChatIsOpenAgainByThen() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("reject_once" to "no"))) }
        val vm = open()
        ws.permissionResult = PermissionResult.Failed(null, "timeout")
        ws.replies = CompletableDeferred()
        say(vm, "Do something else")
        vm.show("c2")
        runCurrent()
        vm.show("c1")
        runCurrent()
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals("Do something else", vm.composer.value.draft.text)
    }

    @Test
    fun anOwnAnswerThatWasNotSentComesBackToTheChatThatWasLeft() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(pendingQuestions = listOf(question("q1").copy(allowFreeText = true))) }
        val vm = open()
        ws.questionResult = QuestionResult.Failed(null, "timeout")
        ws.replies = CompletableDeferred()
        say(vm, "Neither of them")
        vm.show("c2")
        runCurrent()
        ws.replies?.complete(Unit)
        runCurrent()
        assertNull("another chat is on the screen", vm.composer.value.notice)
        vm.show("c1")
        runCurrent()
        assertEquals("Neither of them", vm.composer.value.draft.text)
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).title)
    }

    @Test
    fun anOwnAnswerThatWasNotSentIsInTheFieldAgainAndNotInTheCard() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(pendingQuestions = listOf(question("q1").copy(allowFreeText = true))) }
        val vm = open()
        ws.questionResult = QuestionResult.Failed(null, "timeout")
        say(vm, "Neither of them")
        assertEquals("Neither of them", vm.composer.value.draft.text)
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).title)
        assertFalse("nothing that nobody sees can go out", vm.composer.value.question!!.canAnswer())

        ws.questionResult = QuestionResult.Answered
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        runCurrent()
        assertEquals("a pick does not drop them", "Neither of them", vm.composer.value.draft.text)
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals(listOf("Neither of them"), ws.questionAnswers.last().second)
    }

    @Test
    fun aPickIsStillTheReadersAfterTheyLookedAtAnotherChatWithAQuestion() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingQuestions = listOf(question("q1"))) }
        ws.transcriptOf("c2").value = ws.transcriptOf("c2").value.copy(pendingQuestions = listOf(question("q2")))
        val vm = open()
        fun picked() = vm.composer.value.question?.let { it.requestId to it.steps.single().selected }
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        runCurrent()
        vm.show("c2")
        runCurrent()
        assertEquals("q2" to setOf("a"), picked())
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("a")))
        runCurrent()
        vm.show("c1")
        runCurrent()
        assertEquals("q1" to setOf("b"), picked())

        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Submit))
        runCurrent()
        vm.show("c2")
        runCurrent()
        vm.show("c1")
        runCurrent()
        assertTrue("its answer is on the way", vm.composer.value.question!!.submitting)
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals(listOf("q1" to listOf("b")), ws.questionAnswers)
    }

    @Test
    fun anAnswerOnItsWayIsShownAlsoAfterTheChatWasLeftAndIsNotGivenTwice() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        val card = permission("allow_once" to "yes", "reject_once" to "no")
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card)) }
        val vm = open()
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "yes"))
        runCurrent()
        assertEquals(PermissionAnswer("yes"), vm.composer.value.permission?.sent)
        vm.show("c2")
        runCurrent()
        vm.show("c1")
        runCurrent()
        assertEquals(PermissionAnswer("yes"), vm.composer.value.permission?.sent)
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "no"))
        vm.onComposer(ComposerEvent.DraftChanged(ComposerDraft("Do something else")))
        runCurrent()
        assertEquals("words cannot overtake an Allow", SendMode.Sending, vm.composer.value.sendMode)
        vm.onComposer(ComposerEvent.Send)
        runCurrent()
        assertEquals(listOf<Pair<String, String?>>("req-1" to "yes"), ws.answers)
        assertTrue(ws.submitted.isEmpty())
        ws.replies?.complete(Unit)
        runCurrent()
        assertNull(vm.composer.value.permission?.sent)
        assertNull(vm.composer.value.notice)
        assertEquals("Do something else", vm.composer.value.draft.text)
    }

    @Test
    fun aPermissionAnswerThatDidNotGoThroughHasWords() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes"))) }
        val vm = open()
        fun after(result: PermissionResult): ComposerNotice.TurnError {
            ws.permissionResult = result
            vm.onComposer(ComposerEvent.RespondPermission("req-1", "yes"))
            runCurrent()
            assertNull("it can be answered again", vm.composer.value.permission?.sent)
            return vm.composer.value.notice as ComposerNotice.TurnError
        }
        val failed = after(PermissionResult.Failed(null, null))
        assertEquals("The answer was not sent." to "Try again.", failed.title to failed.message)
        val late = after(PermissionResult.AlreadyResolved)
        assertEquals("Already answered" to "Another device answered it, or the agent stopped waiting for it.", late.title to late.message)
    }

    @Test
    fun anAnswerThatGoesThroughTakesTheWordsOfTheFailedOneAway() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes", "reject_once" to "no"))) }
        val vm = open()
        ws.permissionResult = PermissionResult.Failed(null, "timeout")
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "yes"))
        runCurrent()
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).title)
        ws.permissionResult = PermissionResult.Answered
        vm.onComposer(ComposerEvent.RespondPermission("req-1", "yes"))
        runCurrent()
        assertNull(vm.composer.value.notice)
    }

    @Test
    fun wordsAnswerTheRequestThatShowsAndNotTheQuestionBehindIt() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model {
            copy(
                items = items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = permission("allow_once" to "yes", "reject_once" to "no")),
                pendingQuestions = listOf(question("q1").copy(allowFreeText = true)),
            )
        }
        val vm = open()
        say(vm, "Do something else")
        assertEquals(listOf<Pair<String, String?>>("req-1" to "no"), ws.answers)
        assertTrue(ws.questionAnswers.isEmpty())
        assertEquals(listOf("Do something else"), ws.submitted.map { it.third })
    }

    @Test
    fun wordsUnderAFormDeclineIt() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(pendingElicitations = listOf(form("f1"))) }
        val vm = open()
        say(vm, "Use the test account")
        assertEquals(listOf<Pair<String, ElicitationReply>>("f1" to ElicitationReply.Decline), ws.elicitationReplies)
        assertEquals(listOf("Use the test account"), ws.submitted.map { it.third })
    }

    private fun form(id: String) = ElicitationCard(id, chat, agent, "Where can the test keep its data?", ElicitationAsk.Url("https://example.com/$id"))

    private fun question(id: String) = QuestionCard(id, chat, agent, "Which one, $id?", listOf(QuestionOption("a", "A"), QuestionOption("b", "B")))

    @Test
    fun anAnswerThatFailsLateLeavesTheNextQuestionAlone() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingQuestions = listOf(question("q1"))) }
        val vm = open()
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("a")))
        runCurrent()
        ws.questionResult = QuestionResult.Failed(null, "timeout")
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Submit))
        model { copy(pendingQuestions = listOf(question("q2"))) }
        runCurrent()
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals("The answer was not sent.", (vm.composer.value.notice as ComposerNotice.TurnError).title)
        assertEquals("q2", vm.composer.value.question?.requestId)
        assertEquals(setOf("b"), vm.composer.value.question?.steps?.single()?.selected)
    }

    private val linear = InstallReview(transport = "http", url = "https://mcp.linear.app/mcp")

    private fun install(review: InstallCardReview? = InstallCardReview(linear, "plan-1", "digest-1"), error: String? = null, fields: List<InstallField> = emptyList()) =
        InstallCard("mcp-1", chat, agent, "Linear", "Linear", "http", fields, review, error)

    @Test
    fun anInstallIsAnsweredOnceAndTheHeaderSaysTheChatNeedsYou() = runTest(main.dispatcher) {
        ws.live("c1")
        running()
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        assertEquals(ChatHeaderStatus.NeedsYou, vm.status.value)
        assertEquals("Studio", vm.composer.value.install?.computer)
        vm.onComposer(ComposerEvent.ShowInstall("mcp-1"))
        vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
        runCurrent()
        assertEquals(InstallStep.Installing, vm.composer.value.install?.step)
        vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
        vm.onComposer(ComposerEvent.Install(InstallEvent.Decline))
        runCurrent()
        assertEquals(listOf("mcp-1"), ws.installAnswers.map { it.first })
        assertTrue(ws.installAnswers.single().second is InstallAnswer.Approve)

        model { copy(pendingInstalls = listOf(install(error = "The review expired. Read it again, then choose Install."))) }
        runCurrent()
        assertNull("the computer answered, so it can be answered again", vm.composer.value.install?.step)
        assertEquals("The review expired. Read it again, then choose Install.", vm.composer.value.install?.problem)

        model {
            copy(
                pendingInstalls = emptyList(),
                installEnded = InstallEnded("mcp-1", "installed", "Linear", "id-1", listOf(InstallNextStep("oauth", message = "Use the button on the card.")), signInNeeded = true),
            )
        }
        runCurrent()
        assertNull(vm.composer.value.install)
        assertEquals("Linear is added", vm.composer.value.installOutcome?.title)
        assertEquals(listOf("Sign in to it: open Settings, then Connectors."), vm.composer.value.installOutcome?.lines)
        vm.onComposer(ComposerEvent.CloseOutcome("mcp-1"))
        runCurrent()
        assertNull(vm.composer.value.installOutcome)

        vm.show("c2")
        runCurrent()
        vm.show("c1")
        runCurrent()
        assertNull("what was put away stays away", vm.composer.value.installOutcome)
    }

    @Test
    fun everyAnswerThatDidNotGoThroughHasWords() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        fun problemOf(result: InstallAnswerResult): String? {
            ws.installResult = result
            vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
            runCurrent()
            assertNull(vm.composer.value.install?.step)
            return vm.composer.value.install?.problem
        }
        assertEquals("That was too soon after the card changed. Read it, then try again.", problemOf(InstallAnswerResult.TooEarly))
        assertEquals("This phone may not add connectors on Studio. Answer it there.", problemOf(InstallAnswerResult.NotAllowed(null)))
        assertEquals("Studio did not take the answer. Try again.", problemOf(InstallAnswerResult.Failed(null, null)))
        problemOf(InstallAnswerResult.AlreadyAnswered)
        model { copy(pendingInstalls = emptyList()) }
        runCurrent()
        assertEquals("Already answered", vm.composer.value.installOutcome?.title)
    }

    /** After an approval the computer asks the address whether it needs a sign-in, for up to 10 s, and only then says how it ended. */
    @Test
    fun anInstallWaitsLongerThanTheComputerChecksTheAddress() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
        runCurrent()
        advanceTimeBy(10_500)
        runCurrent()
        assertEquals(InstallStep.Installing, vm.composer.value.install?.step)
    }

    @Test
    fun anInstallThatWasAnsweredElsewhereIsSaidInItsOwnChat() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        ws.installResult = InstallAnswerResult.AlreadyAnswered
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
        runCurrent()
        vm.show("c2")
        model { copy(pendingInstalls = emptyList()) }
        ws.replies?.complete(Unit)
        runCurrent()
        assertNull("another chat is on the screen", vm.composer.value.installOutcome)
        assertNull(vm.composer.value.notice)
        vm.show("c1")
        runCurrent()
        assertEquals("Already answered", (vm.composer.value.notice as ComposerNotice.TurnError).title)
    }

    @Test
    fun howAnInstallEndedWinsOverAlreadyAnswered() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        ws.installResult = InstallAnswerResult.AlreadyAnswered
        vm.onComposer(ComposerEvent.Install(InstallEvent.Install))
        model { copy(pendingInstalls = emptyList()) }
        runCurrent()
        assertEquals("Already answered", vm.composer.value.installOutcome?.title)
        vm.onComposer(ComposerEvent.CloseOutcome("mcp-1"))
        runCurrent()
        assertNull(vm.composer.value.installOutcome)
        model { copy(installEnded = InstallEnded("mcp-1", "installed", "Linear", "id-1", emptyList(), signInNeeded = false)) }
        runCurrent()
        assertEquals("Linear is added", vm.composer.value.installOutcome?.title)
        vm.onComposer(ComposerEvent.CloseOutcome("mcp-1"))
        runCurrent()
        assertNull("it does not go back to the first words", vm.composer.value.installOutcome)
    }

    @Test
    fun aComputerThatSaysNothingMoreLetsTheAnswerBeGivenAgain() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingInstalls = listOf(install())) }
        val vm = open()
        vm.onComposer(ComposerEvent.Install(InstallEvent.Decline))
        runCurrent()
        assertEquals(InstallStep.Declining, vm.composer.value.install?.step)
        advanceTimeBy(ChatViewModel.INSTALL_WAIT_MS + 1)
        runCurrent()
        assertNull(vm.composer.value.install?.step)
    }

    @Test
    fun aFormThatFailsLateKeepsWhatWasTypedInTheNextOne() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingElicitations = listOf(form("f1"))) }
        val vm = open()
        ws.elicitationResult = ElicitationResult.Failed(null, "timeout")
        ws.replies = CompletableDeferred()
        vm.onComposer(ComposerEvent.Elicitation(ElicitationEvent.Save))
        model { copy(pendingElicitations = listOf(form("f2"))) }
        runCurrent()
        vm.onComposer(ComposerEvent.Elicitation(ElicitationEvent.SetText("name", "login_test")))
        ws.replies?.complete(Unit)
        runCurrent()
        assertEquals("f2", vm.composer.value.elicitation?.requestId)
        assertEquals(1, vm.composer.value.elicitation?.values?.size)
    }

    @Test
    fun twoQuickPicksBothCountWhileTheModelPickerIsMade() = runTest(main.dispatcher) {
        ws.live("c1")
        model { copy(pendingQuestions = listOf(question("q1").copy(multiSelect = true))) }
        val vm = open(compute = StandardTestDispatcher(testScheduler))
        ws.agentCatalogs.value = mapOf(Fixtures.claude.configId to AgentCatalog(settings = mapOf("opus" to KnownSettings(emptyList(), at = 1))))
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("a")))
        vm.onComposer(ComposerEvent.Question(QuestionEvent.Pick("b")))
        runCurrent()
        assertEquals(setOf("a", "b"), vm.composer.value.question?.steps?.single()?.selected)
    }
}
