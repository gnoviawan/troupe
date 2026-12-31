package dev.usetroupe.android

import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.domain.SwitchChain
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.TranscriptRepository
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.ScriptedHost
import dev.usetroupe.android.feature.chat.composer.ContextMeter
import dev.usetroupe.android.feature.chat.composer.ReportedCost
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.ui.WorkMapping
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * A chat this phone was not in, opened while its agent works: the context ring and the step of the plan come from the
 * computer's answer, before the agent reports either again.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class OpenedChatScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val scope = CoroutineScope(Dispatchers.Unconfined + SupervisorJob())

    @After
    fun tearDown() = scope.cancel()

    /** The chat as [answer] opens it, and the first words the agent writes after that. */
    private fun opened(answer: String): TranscriptModel {
        val host = ScriptedHost(mutableMapOf("get_session_payload_tail" to answer))
        val repository = TranscriptRepository(host, Fixtures.HOST_A, scope, compute = Dispatchers.Unconfined)
        val model = runBlocking { repository.open(SessionId(CHAT)) }.value
        val words =
            """{"agentId":"agent-1","sessionId":"$CHAT","role":"agent","messageId":"m2","content":{"type":"text","text":"The cookie is set after the redirect now. Next I run the login test again."}}"""
        return TranscriptFold.apply(model, 13, SessionEvents.decode(WsEventType.MessageChunk, TroupeJson.parseToJsonElement(words)), atMs = Fixtures.NOW)
    }

    @Test
    fun theRingAndTheStepAreThereAtOnce() {
        val ws = FakeWorkspace().apply {
            live(CHAT)
            transcript(CHAT, opened(answer(planSeq = 6)))
        }
        val app = AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            FakeSessions(ws),
            LastPlace(hostId = Fixtures.HOST_A, chatId = CHAT),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()

        assertEquals("Step 2 of 3", app.vms.chat.work.value.working?.text)
        assertEquals(
            ContextMeter(used = 124_000, size = 200_000, cost = ReportedCost(0.25, "USD"), canCompact = false),
            app.vms.chat.composer.value.context,
        )
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/app_17_chat_just_opened_dark.png")
    }

    /** As with a plan heard live, one from before the running turn says nothing about it. */
    @Test
    fun thePlanOfAnEarlierTurnStaysAway() {
        val work = WorkMapping.work(opened(answer(planSeq = 2)), chat = null, agentLive = true, canControl = true, nowMs = Fixtures.NOW)
        assertEquals("Working", work.working?.text)
        assertEquals(emptyList<PlanItem>(), work.plan)
    }

    /** A long turn: the page starts in the middle of it, so nothing on it says where the turn began. */
    @Test
    fun aPlanFromBeforeThePageStaysAwayWhenThePageHasNoPrompt() {
        fun work(model: TranscriptModel) = WorkMapping.work(model, chat = null, agentLive = true, canControl = true, nowMs = Fixtures.NOW)

        val before = opened(answer(planSeq = 6, fromPrompt = false))
        assertEquals("Working", work(before).working?.text)
        assertEquals(emptyList<PlanItem>(), work(before).plan)

        // A session it continues stands above the page; its prompt did not start this turn.
        val old = TranscriptItem.UserMessage(
            key = "${SwitchChain.SPLICE_PREFIX}old:turn:t0",
            seq = -9,
            turnId = TurnId("t0"),
            blocks = emptyList(),
            text = "Why is the login slow?",
        )
        val continued = work(before.copy(items = listOf(old) + before.items))
        assertEquals("Working", continued.working?.text)
        assertEquals(emptyList<PlanItem>(), continued.plan)

        assertEquals("Step 2 of 3", work(opened(answer(planSeq = 8, fromPrompt = false))).working?.text)
    }

    private companion object {
        const val CHAT = "c2"

        /**
         * `get_session_payload_tail`: two turns, the second one running, and the newest usage and plan of the log.
         * Without [fromPrompt] the page has only the last message.
         */
        fun answer(planSeq: Long, fromPrompt: Boolean = true) =
            """{"metadata":{"id":"$CHAT","agentId":"agent-1","title":"Fix the login","messageCount":4,"lastSeq":12,"logEpoch":"e1","status":"active","turnActive":true},"messages":[""" +
                (if (fromPrompt) TO_THE_PROMPT else "") +
                """{"id":"snapshot:agent:7","role":"agent","blocks":[{"type":"text","text":"I will set the cookie first."}],"streaming":false,"timestamp":${Fixtures.NOW - 80_000},"seq":7}],""" +
                """"usage":{"used":124000,"size":200000,"cost":{"amount":0.25,"currency":"USD"},"seq":12},""" +
                """"plan":{"entries":[{"content":"Read the code","priority":"high","status":"completed"},{"content":"Write the fix","priority":"high","status":"in_progress"},{"content":"Run the test ten times","priority":"medium","status":"pending"}],"seq":$planSeq}}"""

        private val TO_THE_PROMPT =
            """{"id":"turn:t1","role":"user","blocks":[{"type":"text","text":"Why does the login test fail?"}],"streaming":false,"timestamp":${Fixtures.NOW - 400_000},"seq":1},""" +
                """{"id":"snapshot:agent:3","role":"agent","blocks":[{"type":"text","text":"It reads the page before the session cookie is set."}],"streaming":false,"timestamp":${Fixtures.NOW - 390_000},"seq":3},""" +
                """{"id":"turn:t2","role":"user","blocks":[{"type":"text","text":"Fix it, and run the test ten times."}],"streaming":false,"timestamp":${Fixtures.NOW - 84_000},"seq":5},"""
    }
}
