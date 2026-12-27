package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.InMemoryPushSettings
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.data.push.RequestAnswer
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.PushConfigReply
import dev.usetroupe.android.core.model.PushKeys
import dev.usetroupe.android.core.model.PushSubscribePayload
import dev.usetroupe.android.core.model.PushSubscribeReply
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.PushUnsubscribePayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.ui.MainDispatcherRule
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PushNotificationsTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val needsYou = NotificationChoices(needsYou = true)

    private inner class World(scope: TestScope, choices: NotificationChoices = needsYou, saved: List<String> = listOf(HOST_A)) {
        val studio = computer("key-a", "sub-a")
        val laptop = computer("key-b", "sub-b")
        val reach = FakeReach(mapOf(HOST_A to studio, HOST_B to laptop))
        val board = FakeBoard()
        val transport = FakeTransport()
        val settings = InMemoryPushSettings(choices)
        val foreground = MutableStateFlow(false)
        val hosts = FakeHostsPort(saved.map { Fixtures.host(it, if (it == HOST_A) "Studio" else "Laptop") })
        val workspace = FakeWorkspace()
        var endpoints = 0
        val push: PushNotifications

        init {
            // With a kind already on, the first registration comes while the constructor still runs.
            var made: PushNotifications? = null
            val early = mutableListOf<String>()
            fun arrive(hostId: String) = made?.onEndpoint(hostId, endpoint("$hostId-$endpoints")) ?: early.add(hostId)
            transport.onRegister = { arrive(it) }
            push = PushNotifications(
                settings, board, transport, reach, hosts, FakeSessions(workspace), foreground, scope.backgroundScope, canAskToUnlock = true,
            )
            made = push
            early.forEach(::arrive)
        }

        fun receive(kind: String, chat: String? = "c2", body: String = "Approval needed: bun test", event: String = "e1", host: String = HOST_A) = push.onMessage(
            host,
            """{"v":1,"eventId":"$event","hostId":"$host",${chat?.let { "\"chatId\":\"$it\"," }.orEmpty()}"kind":"$kind","url":"/","title":"Add dark mode","body":"$body"}""",
        )
    }

    private fun computer(key: String, id: String) = FakeComputer().apply {
        replies["push.config"] = PushConfigReply(key, supported = true)
        replies["push.subscribe"] = PushSubscribeReply(id)
        replies["push.unsubscribe"] = Empty
    }

    private fun endpoint(name: String) = PushSubscription("https://push.example/$name", PushKeys("p", "a"))

    private fun page(error: LastTurnError? = null) =
        MaterializedSessionPayload(SessionPayloadMetadata(SessionId("c2"), messageCount = 1, lastSeq = 1, lastTurnError = error), messages = emptyList())

    private fun off(scope: TestScope, saved: List<String> = listOf(HOST_A)) = World(scope, NotificationChoices(), saved)

    @Test
    fun turningAKindOnSubscribesEachComputerWithItsOwnKey() = runTest(main.dispatcher) {
        val w = off(this, listOf(HOST_A, HOST_B))
        assertEquals(emptyList<Any>(), w.transport.registered)

        w.push.setChoices(needsYou)
        runCurrent()

        assertEquals(listOf(HOST_A to "key-a", HOST_B to "key-b"), w.transport.registered)
        val sent = w.studio.payloads("push.subscribe").single() as PushSubscribePayload
        assertEquals("https://push.example/$HOST_A-0", sent.subscription.endpoint)
        assertEquals("https://app.usetroupe.dev", sent.origin)
        assertEquals(mapOf(HOST_A to ComputerPush.On, HOST_B to ComputerPush.On), w.push.state.value.computers)
        assertEquals("sub-b", w.settings.registrations.value[HOST_B]?.id)
    }

    @Test
    fun withoutAndroidsPermissionNothingIsSubscribed() = runTest(main.dispatcher) {
        val w = off(this)
        w.board.allowed = false
        w.push.recheck()
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(emptyList<Any>(), w.transport.registered)

        w.board.allowed = true
        w.push.recheck()
        runCurrent()
        assertEquals(listOf(HOST_A to "key-a"), w.transport.registered)
    }

    @Test
    fun turningTheLastKindOffEndsEverySubscription() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(needsYou)
        runCurrent()
        w.push.setChoices(NotificationChoices(showCommand = true))
        runCurrent()

        assertEquals(PushUnsubscribePayload("sub-a"), w.studio.payloads("push.unsubscribe").single())
        assertEquals(listOf(HOST_A), w.transport.ended)
        assertEquals(emptyMap<String, Any>(), w.settings.registrations.value)
    }

    @Test
    fun aChangedEndpointReplacesTheOldSubscription() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(needsYou)
        runCurrent()
        w.studio.replies["push.subscribe"] = PushSubscribeReply("sub-new")
        w.endpoints = 1
        w.push.onEndpoint(HOST_A, endpoint("$HOST_A-1"))
        runCurrent()

        val sent = w.studio.payloads("push.subscribe").map { (it as PushSubscribePayload).subscription.endpoint }
        assertEquals(listOf("https://push.example/$HOST_A-0", "https://push.example/$HOST_A-1"), sent)
        assertEquals(listOf(PushUnsubscribePayload("sub-a")), w.studio.payloads("push.unsubscribe"))
        assertEquals("sub-new", w.settings.registrations.value[HOST_A]?.id)
    }

    @Test
    fun aComputerThatIsAwayIsAskedAgainWhenItConnects() = runTest(main.dispatcher) {
        val w = off(this)
        w.reach.away += HOST_A
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(ComputerPush.NotReached, w.push.state.value.computers[HOST_A])

        w.reach.away.clear()
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun aRefusedRegistrationIsAskedAgain() = runTest(main.dispatcher) {
        val w = off(this)
        val works = w.transport.onRegister
        w.transport.onRegister = { w.push.onRegistrationFailed(it) }
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(1, w.transport.registered.size)

        w.transport.onRegister = works
        advanceTimeBy(3_001)
        runCurrent()
        assertEquals(2, w.transport.registered.size)
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun turningItOffWhileTheFirstRegistrationWaitsLeavesNothingBehind() = runTest(main.dispatcher) {
        val w = off(this)
        w.transport.onRegister = { w.push.onRegistrationFailed(it) }
        w.push.setChoices(needsYou)
        runCurrent()
        w.push.setChoices(NotificationChoices())
        runCurrent()
        advanceTimeBy(60_000)

        assertEquals(1, w.transport.registered.size)
        assertEquals(listOf(HOST_A), w.transport.ended)
        assertEquals(emptyList<Any?>(), w.studio.payloads("push.subscribe"))
        assertEquals(emptyMap<String, Any>(), w.settings.registrations.value)
    }

    @Test
    fun anOlderComputerIsNamedAsTooOld() = runTest(main.dispatcher) {
        val w = off(this)
        w.studio.refuse("push.config", "unsupported")
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(ComputerPush.TooOld, w.push.state.value.computers[HOST_A])
        assertEquals(emptyList<Any>(), w.transport.registered)
    }

    @Test
    fun forgettingAComputerEndsItsMessagesAndItsNotifications() = runTest(main.dispatcher) {
        val w = off(this, listOf(HOST_A, HOST_B))
        w.push.setChoices(needsYou)
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        w.receive("permission-needed")
        w.receive("permission-needed", host = HOST_B)
        runCurrent()

        w.push.forget(HOST_A)

        assertEquals(listOf(ChatPlace(HOST_B, "c2")), w.board.standing.keys.toList())
        assertEquals(listOf(HOST_A), w.transport.ended)
        assertEquals(PushUnsubscribePayload("sub-a"), w.studio.payloads("push.unsubscribe").single())
    }

    @Test
    fun signingOutTurnsEverythingOffAndTellsTheComputers() = runTest(main.dispatcher) {
        val w = off(this, listOf(HOST_A, HOST_B))
        w.push.setChoices(needsYou.copy(showCommand = true))
        w.reach.connected.value = setOf(HOST_A, HOST_B)
        runCurrent()
        w.receive("permission-needed")
        runCurrent()

        w.push.signOut()
        runCurrent()

        assertEquals(NotificationChoices(showCommand = true), w.push.state.value.choices)
        assertEquals(setOf(HOST_A, HOST_B), w.transport.ended.toSet())
        assertEquals(listOf(PushUnsubscribePayload("sub-a")), w.studio.payloads("push.unsubscribe"))
        assertEquals(listOf(PushUnsubscribePayload("sub-b")), w.laptop.payloads("push.unsubscribe"))
        assertEquals(0, w.board.standing.size)
    }

    @Test
    fun aMessageBecomesANotificationAndSaysWhichComputer() = runTest(main.dispatcher) {
        val w = World(this, saved = listOf(HOST_A, HOST_B))
        w.receive("permission-needed", host = HOST_B)
        runCurrent()
        assertEquals(
            Notice(ChatPlace(HOST_B, "c2"), NoticeChannel.NeedsYou, "Add dark mode", "Needs you. Wants your approval.", computer = "Laptop"),
            w.board.standing.values.single(),
        )
    }

    @Test
    fun aComputerThisPhoneForgotStaysSilent() = runTest(main.dispatcher) {
        val w = World(this, saved = listOf(HOST_A))
        w.receive("permission-needed", host = HOST_B)
        runCurrent()
        assertEquals(0, w.board.shown)
    }

    @Test
    fun theChatOnScreenMakesNoNotification() = runTest(main.dispatcher) {
        val w = World(this)
        w.foreground.value = true
        w.push.showing(ChatPlace(HOST_A, "c2"))
        w.receive("permission-needed")
        runCurrent()
        assertEquals(0, w.board.shown)

        w.receive("permission-needed", chat = "c3")
        runCurrent()
        assertEquals(listOf(ChatPlace(HOST_A, "c3")), w.board.standing.keys.toList())

        w.foreground.value = false
        w.receive("permission-needed", event = "e2")
        runCurrent()
        assertTrue(ChatPlace(HOST_A, "c2") in w.board.standing)
    }

    @Test
    fun openingTheChatTakesItsNotificationAway() = runTest(main.dispatcher) {
        val w = World(this)
        w.receive("question-waiting")
        w.receive("question-waiting", chat = "c3")
        runCurrent()
        w.push.showing(ChatPlace(HOST_A, "c2"))
        runCurrent()
        assertEquals("the app is still in the background", 2, w.board.standing.size)
        w.foreground.value = true
        runCurrent()
        assertEquals(listOf(ChatPlace(HOST_A, "c3")), w.board.standing.keys.toList())
    }

    @Test
    fun anAnswerElsewhereTakesItAway() = runTest(main.dispatcher) {
        val w = World(this)
        fun waits(on: Boolean) {
            w.workspace.chats.value = Fixtures.chats.map { if (it.id.value == "c2") it.copy(needsYou = on) else it }
        }
        waits(true)
        w.receive("question-waiting")
        runCurrent()
        assertEquals(1, w.board.standing.size)
        waits(false)
        runCurrent()
        assertEquals(0, w.board.standing.size)
    }

    @Test
    fun aFinishedTurnIsSortedByHowItEnded() = runTest(main.dispatcher) {
        val w = World(this, NotificationChoices(problems = true))
        w.studio.replies["get_session_payload_tail"] = page()
        w.receive("turn-finished", body = "Agent finished")
        runCurrent()
        assertEquals("Finished is off", 0, w.board.shown)

        w.studio.replies["get_session_payload_tail"] = page(LastTurnError(StopReason.Error, "limit", providerCode = "provider_quota_exceeded"))
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals("Stopped at the usage limit.", w.board.standing.values.single().text)
    }

    @Test
    fun finishedIsForSomeoneWhoIsAway() = runTest(main.dispatcher) {
        val w = World(this, NotificationChoices(finished = true))
        w.studio.replies["get_session_payload_tail"] = page()
        w.foreground.value = true
        w.receive("turn-finished", body = "Agent finished")
        runCurrent()
        assertEquals(0, w.board.shown)
        w.foreground.value = false
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals("Finished.", w.board.standing.values.single().text)
    }

    @Test
    fun aTurnThatEndedTakesItsNeedsYouAway() = runTest(main.dispatcher) {
        val w = World(this)
        w.receive("permission-needed")
        runCurrent()
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals(0, w.board.standing.size)
    }

    private fun waitingRequest(command: String? = null) = SessionEvent.PermissionRequested(
        agentId = AgentId("agent-1"),
        sessionId = SessionId("c2"),
        requestId = "e1",
        toolCall = ToolCallUpdate("tool-1", title = command),
        options = listOf(
            PermissionOption("yes-always", "Always", PermissionOptionKind.AllowAlways),
            PermissionOption("yes", "Allow", PermissionOptionKind.AllowOnce),
            PermissionOption("no", "Reject", PermissionOptionKind.RejectOnce),
        ),
    )

    private fun shown(w: World) = w.board.standing.values.single().let { it.text to it.buttons }

    /** A computer whose message names no command (`push/payload.rs` before its answer buttons). */
    @Test
    fun aMessageWithoutTheCommandGetsItFromTheChat() = runTest(main.dispatcher) {
        val w = World(this, needsYou.copy(showCommand = true, answerButtons = true))
        w.studio.waiting = listOf(waitingRequest("npm test -- auth"))
        w.receive("permission-needed", body = "Approval needed")
        runCurrent()
        assertEquals("Needs you to allow: npm test -- auth" to listOf(NoticeButton.AllowOnce, NoticeButton.Reject), shown(w))
    }

    private fun slowComputer(scope: TestScope, readMs: Long = 3_000) = World(scope, needsYou.copy(showCommand = true, answerButtons = true)).apply {
        studio.waiting = listOf(waitingRequest("npm test -- auth"))
        studio.readMs = readMs
        receive("permission-needed", body = "Approval needed")
    }

    @Test
    fun aSlowComputerDoesNotHoldTheSoundBack() = runTest(main.dispatcher) {
        val w = slowComputer(this)
        advanceTimeBy(1_000)
        val first = w.board.standing.values.single()
        assertEquals("Needs you. Wants your approval." to emptyList<NoticeButton>(), first.text to first.buttons)
        assertTrue("no button may change under a thumb", first.unsettled)

        advanceTimeBy(3_000)
        assertEquals("Needs you to allow: npm test -- auth" to listOf(NoticeButton.AllowOnce, NoticeButton.Reject), shown(w))
        assertEquals("one sound", 1, w.board.loud)
    }

    @Test
    fun aNotificationSwipedAwayMeanwhileStaysAway() = runTest(main.dispatcher) {
        val w = slowComputer(this)
        advanceTimeBy(1_000)
        w.board.clear(ChatPlace(HOST_A, "c2"))
        advanceTimeBy(3_000)
        assertEquals(0, w.board.standing.size)
    }

    @Test
    fun withoutAnAnswerFromTheComputerRejectIsStillThere() = runTest(main.dispatcher) {
        val w = slowComputer(this, readMs = 60_000)
        advanceTimeBy(9_000)
        assertEquals("Needs you. Wants your approval." to listOf(NoticeButton.Reject), shown(w))
    }

    @Test
    fun aButtonAnswersTheRequestAndTakesTheNotificationAway() = runTest(main.dispatcher) {
        val w = World(this, needsYou.copy(showCommand = true, answerButtons = true))
        w.studio.waiting = listOf(waitingRequest())
        w.studio.replies["respond_permission"] = Empty
        w.receive("permission-needed")
        runCurrent()
        assertEquals("e1", w.board.standing.values.single().requestId)

        var done = 0
        w.push.answer(ChatPlace(HOST_A, "c2"), "e1", RequestAnswer.AllowOnce, "Add dark mode") { done++ }
        runCurrent()

        assertEquals(RespondPermissionPayload(AgentId("agent-1"), "e1", "yes"), w.studio.payloads("respond_permission").single())
        assertEquals(0, w.board.standing.size)
        assertEquals(1, done)
    }

    @Test
    fun anAnswerThatDidNotArriveSaysSo() = runTest(main.dispatcher) {
        val w = World(this)
        w.receive("permission-needed")
        w.reach.away += HOST_A
        var done = 0
        w.push.answer(ChatPlace(HOST_A, "c2"), "e1", RequestAnswer.Reject, "Add dark mode") { done++ }
        runCurrent()
        assertEquals("Your answer was not sent. Open the chat to answer.", w.board.standing.values.single().text)
        assertEquals(1, done)
    }
}
