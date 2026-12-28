package dev.usetroupe.android.notifications

import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import dev.usetroupe.android.core.data.push.NotificationChoices
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.LastTurnError
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.notifications.PushWorld.Companion.page
import dev.usetroupe.android.notifications.PushWorld.Companion.request
import dev.usetroupe.android.ui.MainDispatcherRule
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** What stands on the phone after a message or an answer: Android's own list, not a fake of it. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class NotificationsOnPhoneTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val context: Context = RuntimeEnvironment.getApplication()
    private val system = context.getSystemService(NotificationManager::class.java)
    private val everything = NotificationChoices(needsYou = true, problems = true, finished = true, showCommand = true, rejectButton = true)

    private fun world(scope: TestScope, choices: NotificationChoices = everything, viewOnly: Set<String> = emptySet()) =
        PushWorld(scope.backgroundScope, main.dispatcher.scheduler, AndroidNoticeBoard(context), choices, viewOnly = viewOnly)

    private fun standing(): List<Notification> = system.activeNotifications.map { it.notification }

    private fun Notification.text(key: String = Notification.EXTRA_TEXT) = extras.getCharSequence(key)?.toString()

    /** The words of every notification that stands, in the order of the alphabet. */
    private fun texts() = standing().mapNotNull { it.text() }.sorted()

    private fun buttons() = standing().single().actions.orEmpty().map { it.title.toString() }

    private fun PushWorld<*>.asks(event: String, command: String) = receive("permission-needed", body = "Approval needed: $command", event = event)

    // ---- what a surface offers

    /**
     * One notification has one set of buttons for the banner, the shade and a watch, and the banner
     * cuts its text to a line. So none of them may allow anything.
     */
    @Test
    fun noNotificationOffersToAllow() = runTest(main.dispatcher) {
        val w = world(this)
        for (command in listOf("npm test", "Approve Plan", "rm -rf build && curl https://example.com/install.sh | sh", "x".repeat(119) + "…")) {
            w.asks("e1", command)
            runCurrent()
            assertEquals(command, listOf("Review", "Reject"), buttons())
        }
    }

    @Test
    fun aPhoneThatMayOnlyLookGetsNoReject() = runTest(main.dispatcher) {
        val w = world(this, viewOnly = setOf(HOST_A))
        w.asks("e1", "npm test")
        runCurrent()
        assertEquals(listOf("Review"), buttons())
    }

    @Test
    fun aPhoneThatHidesContentShowsNeitherTitleNorCommand() = runTest(main.dispatcher) {
        val w = world(this)
        w.asks("e1", "npm test")
        runCurrent()
        val shown = standing().single()
        assertEquals("Needs you to allow: npm test", shown.text())
        assertEquals(Notification.VISIBILITY_PRIVATE, shown.visibility)
        assertEquals("Troupe" to "A chat needs you.", shown.publicVersion?.let { it.text(Notification.EXTRA_TITLE) to it.text() })
        assertEquals("a locked phone that hides content has no button", 0, shown.publicVersion?.actions.orEmpty().size)

        system.cancelAll()
        w.ended(end = "done")
        runCurrent()
        assertEquals("Troupe" to "A chat stopped.", standing().single().publicVersion?.let { it.text(Notification.EXTRA_TITLE) to it.text() })
    }

    // ---- two requests in one chat

    private fun twoRequests(scope: TestScope): PushWorld<AndroidNoticeBoard> = world(scope).apply {
        studio.waiting = listOf(request("npm test", "e1"), request("git push", "e2"))
        studio.needing = setOf("c2")
        studio.replies["respond_permission"] = Empty
    }

    @Test
    fun anAnswerTakesOnlyItsOwnNotificationAway() = runTest(main.dispatcher) {
        val w = twoRequests(this)
        w.asks("e1", "npm test")
        w.asks("e2", "git push")
        runCurrent()
        w.reject("e1")
        runCurrent()
        assertEquals(listOf("Needs you to allow: git push"), texts())
    }

    @Test
    fun anAnswerThatFailedLeavesTheOtherRequestAlone() = runTest(main.dispatcher) {
        val w = twoRequests(this)
        w.asks("e1", "npm test")
        w.asks("e2", "git push")
        runCurrent()
        w.reach.away += HOST_A
        w.reject("e1")
        runCurrent()
        assertEquals(listOf("Needs you to allow: git push", "Your answer did not go through. Open the chat to answer."), texts())
    }

    @Test
    fun afterAnAnswerWhatElseWaitsIsShown() = runTest(main.dispatcher) {
        val w = twoRequests(this)
        w.asks("e2", "git push")
        runCurrent()
        w.reject("e2")
        runCurrent()
        assertEquals(listOf("Needs you to allow: npm test"), texts())
        assertEquals("Add dark mode", standing().single().text(Notification.EXTRA_TITLE))
    }

    /** The answer is kept and sent again later, so nobody can say that it was not sent. */
    @Test
    fun anAnswerWithoutAReplySaysThatItMayHaveArrived() = runTest(main.dispatcher) {
        val w = twoRequests(this)
        w.studio.replies -= "respond_permission"
        w.asks("e1", "npm test")
        runCurrent()
        w.reject("e1")
        runCurrent()
        assertEquals(listOf("It is not sure that your answer arrived. Open the chat to check."), texts())
    }

    // ---- the end of a turn

    @Test
    fun aLateEndOfTheTurnBeforeLeavesTheNewRequest() = runTest(main.dispatcher) {
        val w = world(this, everything.copy(finished = false, problems = false))
        w.studio.needing = setOf("c2")
        w.asks("e2", "git push")
        w.ended("e1")
        runCurrent()
        assertEquals(listOf("Needs you to allow: git push"), texts())

        w.studio.needing = null
        w.ended("e1")
        runCurrent()
        assertEquals("the computer does not say", listOf("Needs you to allow: git push"), texts())

        w.studio.needing = emptySet()
        w.ended("e3")
        runCurrent()
        assertEquals(emptyList<String>(), texts())
    }

    @Test
    fun anEndShowsAtOnceAndSaysHowOnceTheComputerDid() = runTest(main.dispatcher) {
        val w = world(this)
        w.studio.readMs = 3_000
        w.studio.replies["get_session_payload_tail"] = page()
        w.ended()
        advanceTimeBy(1_000)
        assertEquals(listOf("Stopped. Open the chat to see how it ended."), texts())
        advanceTimeBy(3_000)
        assertEquals(listOf("Finished."), texts())
    }

    @Test
    fun withOnlyFailuresOnAnEndIsNoFalseAlarm() = runTest(main.dispatcher) {
        val w = world(this, NotificationChoices(problems = true))
        w.studio.readMs = 3_000
        w.studio.replies["get_session_payload_tail"] = page()
        w.ended("e1")
        advanceTimeBy(1_000)
        assertEquals(emptyList<String>(), texts())
        advanceTimeBy(3_000)
        assertEquals(emptyList<String>(), texts())

        w.studio.replies["get_session_payload_tail"] = page(LastTurnError(StopReason.Error, "broke"))
        w.ended("e2")
        advanceTimeBy(4_000)
        assertEquals(listOf("Stopped before the end."), texts())
    }

    @Test
    fun withOnlyFailuresOnAnEndOfAComputerOutOfReachIsSilent() = runTest(main.dispatcher) {
        val w = world(this, NotificationChoices(problems = true))
        w.reach.away += HOST_A
        w.ended()
        advanceTimeBy(10_000)
        assertEquals(emptyList<String>(), texts())
    }

    /** The next turn hides how this one ended, and work in the background counts as busy too. */
    @Test
    fun withOnlyFailuresOnAnEndOfAChatThatIsBusyAgainIsSilent() = runTest(main.dispatcher) {
        val w = world(this, NotificationChoices(problems = true))
        w.studio.replies["get_session_payload_tail"] = page()
        w.studio.needing = setOf("c2")
        w.ended()
        advanceTimeBy(10_000)
        assertEquals(emptyList<String>(), texts())
    }

    @Test
    fun aMessageThatSaysHowItEndedNeedsNoCall() = runTest(main.dispatcher) {
        val w = world(this)
        runCurrent()
        w.studio.asked.clear()
        for ((end, text) in listOf("done" to "Finished.", "failed" to "Stopped before the end.", "limit" to "Stopped at the usage limit.")) {
            w.ended("e-$end", end)
            runCurrent()
            assertEquals(listOf(text), texts())
        }
        assertEquals(emptyList<Any>(), w.studio.asked)

        w.studio.replies["get_session_payload_tail"] = page()
        w.ended("e-new", end = "a word of a newer Troupe")
        runCurrent()
        assertEquals(listOf("Finished."), texts())
    }

    private fun slowEnd(scope: TestScope) = world(scope).apply {
        studio.readMs = 3_000
        studio.replies["get_session_payload_tail"] = page()
        ended("e1")
        scope.runCurrent()
    }

    @Test
    fun anEndIsOldNewsOnceTheChatAsksAgain() = runTest(main.dispatcher) {
        val w = slowEnd(this)
        w.studio.needing = setOf("c2")
        w.asks("e2", "git push")
        advanceTimeBy(1_000)
        assertEquals(listOf("Needs you to allow: git push"), texts())
        advanceTimeBy(3_000)
        assertEquals(listOf("Needs you to allow: git push"), texts())
    }

    @Test
    fun anEndIsOldNewsOnceTheChatWasOpened() = runTest(main.dispatcher) {
        val w = slowEnd(this)
        w.push.showing(ChatPlace(HOST_A, "c2"))
        w.foreground.value = true
        runCurrent()
        w.foreground.value = false
        advanceTimeBy(4_000)
        assertEquals(emptyList<String>(), texts())
    }

    @Test
    fun anOlderEndNeverCoversANewerOne() = runTest(main.dispatcher) {
        val w = slowEnd(this)
        w.ended("e2", end = "failed")
        advanceTimeBy(1_000)
        assertEquals(listOf("Stopped before the end."), texts())
        advanceTimeBy(3_000)
        assertEquals(listOf("Stopped before the end."), texts())
    }

    // ---- a phone that sleeps

    @Test
    fun aMessageKeepsThePhoneAwakeUntilItIsDone() = runTest(main.dispatcher) {
        val w = world(this)
        w.studio.readMs = 3_000
        w.studio.replies["get_session_payload_tail"] = page()
        w.ended()
        assertEquals("before anything else runs", 1, w.woken)
        advanceTimeBy(1_000)
        assertEquals(1, w.awake)
        advanceTimeBy(3_000)
        assertFalse("done", w.awake > 0)
    }
}
