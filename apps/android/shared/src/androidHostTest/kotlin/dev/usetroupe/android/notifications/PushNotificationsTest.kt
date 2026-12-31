package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.PushConfigReply
import dev.usetroupe.android.core.model.PushSubscribePayload
import dev.usetroupe.android.core.model.PushSubscribeReply
import dev.usetroupe.android.core.model.PushUnsubscribePayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.notifications.PushWorld.Companion.endpoint
import dev.usetroupe.android.notifications.PushWorld.Companion.page
import dev.usetroupe.android.notifications.PushWorld.Companion.request
import dev.usetroupe.android.ui.MainDispatcherRule
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PushNotificationsTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val needsYou = NotificationChoices(needsYou = true)

    private fun world(scope: TestScope, choices: NotificationChoices = needsYou, saved: List<String> = listOf(HOST_A)) =
        PushWorld(scope.backgroundScope, main.dispatcher.scheduler, FakeBoard(), choices, saved)

    private fun off(scope: TestScope, saved: List<String> = listOf(HOST_A)) = world(scope, NotificationChoices(), saved)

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
        // `src-tauri/src/web/ws/dispatch.rs`, before push messages existed.
        w.studio.refuse("push.config", "not_implemented")
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(ComputerPush.TooOld, w.push.state.value.computers[HOST_A])
        assertEquals(emptyList<Any>(), w.transport.registered)
    }

    /** The kinds of the newest `push.subscribe`, as they go over the wire. */
    private fun kindsTold(computer: FakeComputer): String {
        val payload = computer.payloads("push.subscribe").last() as PushSubscribePayload
        return TroupeJson.encodeToJsonElement(PushSubscribePayload.serializer(), payload).jsonObject["kinds"].toString()
    }

    @Test
    fun aComputerIsAskedForTheKindsThatShowAndNoOthers() = runTest(main.dispatcher) {
        val w = off(this)
        w.reach.connected.value = setOf(HOST_A)
        fun told(choices: NotificationChoices): String {
            w.push.setChoices(choices)
            runCurrent()
            return kindsTold(w.studio)
        }
        assertEquals("""["permission-needed","question-waiting","device-paired","device-changes-requested"]""", told(needsYou))
        assertEquals("""["permission-needed","question-waiting","device-paired","device-changes-requested","turn-failed"]""", told(needsYou.copy(problems = true)))
        assertEquals("""["turn-failed","turn-finished"]""", told(NotificationChoices(problems = true, finished = true)))
        assertEquals("""["turn-finished"]""", told(NotificationChoices(finished = true)))

        w.push.setChoices(NotificationChoices(finished = true, showCommand = true))
        runCurrent()
        assertEquals("a choice the computer has no part in", 4, w.studio.payloads("push.subscribe").size)
    }

    /** An older Troupe took no notice of the list, and the app cannot see that it was updated. */
    @Test
    fun aComputerThatComesBackUnderTheAppHearsTheKindsAgain() = runTest(main.dispatcher) {
        val w = off(this)
        w.reach.connected.value = setOf(HOST_A)
        w.push.setChoices(needsYou)
        runCurrent()
        fun reconnect(): Int {
            w.reach.connected.value = emptySet()
            runCurrent()
            w.reach.connected.value = setOf(HOST_A)
            runCurrent()
            return w.studio.payloads("push.subscribe").size
        }
        assertEquals("nobody looks", 1, reconnect())
        w.foreground.value = true
        runCurrent()
        assertEquals(2, reconnect())
        assertEquals("sub-a", w.settings.registrations.value[HOST_A]?.id)
        assertEquals("the endpoint did not change", emptyList<Any?>(), w.studio.payloads("push.unsubscribe"))
    }

    @Test
    fun aComputerThatWasAwayHearsOfNewKindsWhenItConnects() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(NotificationChoices(needsYou = true, finished = true))
        runCurrent()
        w.reach.away += HOST_A

        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals("it sends more than is shown, which hides nothing", ComputerPush.On, w.push.state.value.computers[HOST_A])
        w.push.setChoices(needsYou.copy(problems = true))
        runCurrent()
        assertEquals(ComputerPush.NotReached, w.push.state.value.computers[HOST_A])

        w.reach.away.clear()
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        assertEquals("""["permission-needed","question-waiting","device-paired","device-changes-requested","turn-failed"]""", kindsTold(w.studio))
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun thePhoneIsOnlyAskedWhenSomeoneWantsNotifications() = runTest(main.dispatcher) {
        val w = off(this)
        w.transport.onAsk = { assertTrue("the phone is asked away from the main thread", w.background.running) }
        w.foreground.value = true
        runCurrent()
        assertEquals("nothing is on", 0, w.transport.asked)

        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(1, w.transport.asked)
        assertEquals(listOf(HOST_A to "key-a"), w.transport.registered)
        w.foreground.value = false
        w.foreground.value = true
        runCurrent()
        assertEquals("it may have changed while the app was away", 2, w.transport.asked)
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

        assertEquals(listOf(ChatPlace(HOST_B, "c2")), w.board.places)
        assertEquals(listOf(HOST_A), w.transport.ended)
        assertEquals(PushUnsubscribePayload("sub-a"), w.studio.payloads("push.unsubscribe").single())
    }

    /** It stays in the list until the removal is over, and its connection closes before that. */
    @Test
    fun aComputerThatIsLeavingIsNotRegisteredAgain() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(needsYou)
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()

        // On its own: after a suspended call the test runs inside a dispatch, and what the app does next waits for its end.
        backgroundScope.launch { w.push.forget(HOST_A) }
        runCurrent()
        assertEquals(listOf(HOST_A), w.transport.ended)
        w.push.setChoices(needsYou.copy(finished = true))
        runCurrent()
        w.reach.connected.value = emptySet()
        runCurrent()
        assertEquals(1, w.transport.registered.size)
        assertEquals(null, w.settings.registrations.value[HOST_A])

        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        assertEquals("paired again", ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun aComputerThatIsGoneKeepsNoRegistration() = runTest(main.dispatcher) {
        val w = off(this, listOf(HOST_A, HOST_B))
        w.push.setChoices(needsYou)
        runCurrent()
        w.hosts.hosts.value = w.hosts.hosts.value?.filter { it.hostId == HOST_A }
        runCurrent()
        assertEquals(listOf(HOST_B), w.transport.ended)
        assertEquals(setOf(HOST_A), w.settings.registrations.value.keys)
    }

    @Test
    fun aRegistrationThePushServiceEndedIsMadeAgain() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(needsYou)
        runCurrent()
        w.endpoints = 1
        w.push.onUnregistered(HOST_A)
        runCurrent()
        assertEquals(ComputerPush.Failed, w.push.state.value.computers[HOST_A])

        w.push.retry()
        runCurrent()
        assertEquals(listOf(HOST_A to "key-a", HOST_A to "key-a"), w.transport.registered)
        val sent = w.studio.payloads("push.subscribe").last() as PushSubscribePayload
        assertEquals("https://push.example/$HOST_A-1", sent.subscription.endpoint)
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun signingOutTurnsEverythingOffAndTellsTheComputers() = runTest(main.dispatcher) {
        val w = off(this, listOf(HOST_A, HOST_B))
        w.push.setChoices(needsYou.copy(showCommand = true))
        w.reach.connected.value = setOf(HOST_A, HOST_B)
        runCurrent()
        w.receive("permission-needed")
        runCurrent()

        backgroundScope.launch { w.push.signOut() }
        runCurrent()

        assertEquals(NotificationChoices(showCommand = true), w.push.state.value.choices)
        assertEquals(setOf(HOST_A, HOST_B), w.transport.ended.toSet())
        assertEquals(listOf(PushUnsubscribePayload("sub-a")), w.studio.payloads("push.unsubscribe"))
        assertEquals(listOf(PushUnsubscribePayload("sub-b")), w.laptop.payloads("push.unsubscribe"))
        assertEquals(0, w.board.shade.size)
    }

    @Test
    fun aMessageBecomesANotificationAndSaysWhichComputer() = runTest(main.dispatcher) {
        val w = world(this, saved = listOf(HOST_A, HOST_B))
        w.receive("permission-needed", host = HOST_B)
        runCurrent()
        assertEquals(
            Notice(NoticeKey(ChatPlace(HOST_B, "c2"), "e1"), NoticeChannel.NeedsYou, "Add dark mode", "Needs you. Wants your approval.", computer = "Laptop"),
            w.board.shade.values.single(),
        )
    }

    @Test
    fun aComputerThisPhoneForgotStaysSilent() = runTest(main.dispatcher) {
        val w = world(this, saved = listOf(HOST_A))
        w.receive("permission-needed", host = HOST_B)
        runCurrent()
        assertEquals(0, w.board.shown)
    }

    @Test
    fun aComputerThatWasUpdatedIsAskedAgain() = runTest(main.dispatcher) {
        val w = off(this)
        w.reach.connected.value = setOf(HOST_A)
        w.studio.refuse("push.config", "not_implemented")
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals(ComputerPush.TooOld, w.push.state.value.computers[HOST_A])

        w.studio.replies["push.config"] = PushConfigReply("key-a", supported = true)
        w.reach.connected.value = emptySet()
        runCurrent()
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun aQuickOffAndOnLeavesItOn() = runTest(main.dispatcher) {
        val w = off(this)
        w.push.setChoices(needsYou)
        runCurrent()
        w.push.setChoices(NotificationChoices())
        w.push.setChoices(needsYou)
        runCurrent()
        assertEquals("sub-a", w.settings.registrations.value[HOST_A]?.id)
        assertEquals(ComputerPush.On, w.push.state.value.computers[HOST_A])
    }

    @Test
    fun theChatOnScreenMakesNoNotification() = runTest(main.dispatcher) {
        val w = world(this)
        w.foreground.value = true
        w.push.showing(ChatPlace(HOST_A, "c2"))
        w.receive("permission-needed")
        runCurrent()
        assertEquals(0, w.board.shown)

        w.receive("permission-needed", chat = "c3")
        runCurrent()
        assertEquals(listOf(ChatPlace(HOST_A, "c3")), w.board.places)

        w.foreground.value = false
        w.receive("permission-needed", event = "e2")
        runCurrent()
        assertTrue(ChatPlace(HOST_A, "c2") in w.board.places)
    }

    @Test
    fun openingTheChatTakesItsNotificationAway() = runTest(main.dispatcher) {
        val w = world(this)
        w.receive("question-waiting")
        w.receive("question-waiting", chat = "c3")
        runCurrent()
        w.push.showing(ChatPlace(HOST_A, "c2"))
        runCurrent()
        assertEquals("the app is still in the background", 2, w.board.shade.size)
        w.foreground.value = true
        runCurrent()
        assertEquals(listOf(ChatPlace(HOST_A, "c3")), w.board.places)
    }

    @Test
    fun anAnswerElsewhereTakesItAway() = runTest(main.dispatcher) {
        val w = world(this)
        fun waits(on: Boolean) {
            w.workspace.chats.value = Fixtures.chats.map { if (it.id.value == "c2") it.copy(needsYou = on) else it }
        }
        waits(true)
        w.receive("question-waiting")
        runCurrent()
        assertEquals(1, w.board.shade.size)
        waits(false)
        runCurrent()
        assertEquals(0, w.board.shade.size)
    }

    /** After a lost connection the list still says what it said before, and the message is newer. */
    @Test
    fun aChatListThatIsBehindTakesNothingAway() = runTest(main.dispatcher) {
        val w = world(this)
        w.studio.needing = setOf("c2")
        w.receive("question-waiting")
        runCurrent()
        w.workspace.chats.value = Fixtures.chats.map { it.copy(needsYou = false) }
        runCurrent()
        w.workspace.chats.value = emptyList()
        runCurrent()
        w.workspace.chats.value = Fixtures.chats.map { it.copy(needsYou = false) }
        runCurrent()
        assertEquals(1, w.board.shade.size)
    }

    @Test
    fun aMessageForWhatWasAnsweredAlreadyDoesNotStay() = runTest(main.dispatcher) {
        val w = world(this)
        w.reach.connected.value = setOf(HOST_A)
        runCurrent()
        w.receive("permission-needed")
        runCurrent()
        assertEquals(0, w.board.shade.size)
    }

    @Test
    fun aFinishedTurnIsSortedByHowItEnded() = runTest(main.dispatcher) {
        val w = world(this, NotificationChoices(problems = true))
        w.studio.replies["get_session_payload_tail"] = page()
        w.receive("turn-finished", body = "Agent finished")
        runCurrent()
        assertEquals("Finished is off", 0, w.board.shown)

        w.studio.replies["get_session_payload_tail"] = page(LastTurnError(StopReason.Error, "limit", providerCode = "provider_quota_exceeded"))
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals("Stopped at the usage limit.", w.board.shade.values.single().text)
    }

    @Test
    fun finishedIsForSomeoneWhoIsAway() = runTest(main.dispatcher) {
        val w = world(this, NotificationChoices(finished = true))
        w.studio.replies["get_session_payload_tail"] = page()
        w.foreground.value = true
        w.receive("turn-finished", body = "Agent finished")
        runCurrent()
        assertEquals(0, w.board.shown)
        w.foreground.value = false
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals("Finished.", w.board.shade.values.single().text)
    }

    @Test
    fun aTurnThatEndedTakesItsNeedsYouAway() = runTest(main.dispatcher) {
        val w = world(this)
        w.receive("permission-needed")
        runCurrent()
        w.receive("turn-finished", body = "Agent finished", event = "e2")
        runCurrent()
        assertEquals(0, w.board.shade.size)
    }

    private fun shown(w: PushWorld<FakeBoard>) = w.board.shade.values.single().let { it.text to it.canReject }

    /** A computer whose message names no command (`push/payload.rs` before its answer buttons). */
    @Test
    fun aMessageWithoutTheCommandGetsItFromTheChat() = runTest(main.dispatcher) {
        val w = world(this, needsYou.copy(showCommand = true))
        w.studio.waiting = listOf(request("npm test -- auth"))
        w.receive("permission-needed", body = "Approval needed")
        runCurrent()
        assertEquals("Needs you to allow: npm test -- auth" to false, shown(w))
    }

    private fun slowComputer(scope: TestScope, readMs: Long = 3_000) = world(scope, needsYou.copy(showCommand = true, rejectButton = true)).apply {
        studio.waiting = listOf(request("npm test -- auth"))
        studio.readMs = readMs
        receive("permission-needed", body = "Approval needed")
    }

    @Test
    fun aSlowComputerDoesNotHoldTheSoundBack() = runTest(main.dispatcher) {
        val w = slowComputer(this)
        advanceTimeBy(1_000)
        assertEquals("Needs you. Wants your approval." to true, shown(w))

        advanceTimeBy(3_000)
        assertEquals("Needs you to allow: npm test -- auth" to true, shown(w))
        assertEquals("one sound", 1, w.board.loud)
    }

    @Test
    fun aCommandThatArrivesAfterItsSwitchWentOffStaysHidden() = runTest(main.dispatcher) {
        val w = slowComputer(this)
        advanceTimeBy(1_000)
        w.push.setChoices(needsYou.copy(rejectButton = true))
        advanceTimeBy(3_000)
        assertEquals("Needs you. Wants your approval." to true, shown(w))
    }

    @Test
    fun aNotificationSwipedAwayMeanwhileStaysAway() = runTest(main.dispatcher) {
        val w = slowComputer(this)
        advanceTimeBy(1_000)
        w.board.clear(NoticeKey(ChatPlace(HOST_A, "c2"), "e1"))
        advanceTimeBy(3_000)
        assertEquals(0, w.board.shade.size)
    }

    @Test
    fun withoutAnAnswerFromTheComputerRejectIsStillThere() = runTest(main.dispatcher) {
        val w = slowComputer(this, readMs = 60_000)
        advanceTimeBy(9_000)
        assertEquals("Needs you. Wants your approval." to true, shown(w))
    }

    @Test
    fun rejectAnswersTheRequestAndTakesTheNotificationAway() = runTest(main.dispatcher) {
        val w = world(this, needsYou.copy(rejectButton = true))
        w.studio.waiting = listOf(request())
        w.studio.replies["respond_permission"] = Empty
        w.receive("permission-needed")
        runCurrent()
        assertEquals("Needs you. Wants your approval." to true, shown(w))

        var done = 0
        w.reject("e1") { done++ }
        runCurrent()

        assertEquals(RespondPermissionPayload(AgentId("agent-1"), "e1", "no"), w.studio.payloads("respond_permission").single())
        assertEquals(0, w.board.shade.size)
        assertEquals(1, done)
    }

    @Test
    fun aRequestShownAfterAnAnswerMakesOneSound() = runTest(main.dispatcher) {
        val w = world(this, needsYou.copy(rejectButton = true))
        w.studio.waiting = listOf(request(id = "e1"), request(id = "e2"))
        w.studio.needing = setOf("c2")
        w.studio.replies["respond_permission"] = Empty
        w.receive("permission-needed", event = "e1")
        runCurrent()
        w.reject("e1")
        runCurrent()
        assertEquals(listOf("e2"), w.board.shade.keys.map { it.waiting })
        assertEquals(2, w.board.loud)

        w.receive("permission-needed", event = "e2")
        runCurrent()
        assertEquals(listOf("e2"), w.board.shade.keys.map { it.waiting })
        assertEquals("its own message comes without a sound", 2, w.board.loud)

        w.board.clear(NoticeKey(ChatPlace(HOST_A, "c2"), "e2"))
        w.receive("permission-needed", event = "e2")
        runCurrent()
        assertEquals("swiped away, it stays away", 0, w.board.shade.size)
    }

    @Test
    fun anAnswerThatDidNotArriveSaysSo() = runTest(main.dispatcher) {
        val w = world(this)
        w.receive("permission-needed")
        w.reach.away += HOST_A
        var done = 0
        w.reject("e1") { done++ }
        runCurrent()
        assertEquals("Your answer did not go through. Open the chat to answer." to false, shown(w))
        assertEquals(1, done)
    }
}
