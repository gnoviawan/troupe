package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A second tap on the same spot never presses the button that came there meanwhile. One dp is one pixel here. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class SharedPlaceTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var state by mutableStateOf(PickerFakes.idle)
    private lateinit var opening: ComposerOpening

    /** What was pressed, in order. */
    private val pressed = mutableListOf<String>()
    private val voice = object : VoiceInput {
        override var phase: VoicePhase by mutableStateOf(VoicePhase.Idle)
        override val languages = PickerFakes.dictationLanguages
        override fun start() { pressed += "Dictate"; phase = VoicePhase.Listening(text = "run the tests") }
        override fun cancel() { pressed += "Cancel dictation"; phase = VoicePhase.Idle }
        override fun use(): String = "run the tests".also { pressed += "Use"; phase = VoicePhase.Idle }
        override fun allow() = Unit
        override fun retry() = Unit
        override fun showLanguages() = Unit
        override fun pick(tag: String) = Unit
        override fun download(tag: String) = Unit
    }

    /** The computer answers at once: a message empties the field, and Stop ends the turn. */
    private fun onEvent(event: ComposerEvent) {
        when (event) {
            is ComposerEvent.DraftChanged -> state = state.reduce(event)
            ComposerEvent.Send, ComposerEvent.Steer -> { pressed += "$event"; state = state.copy(draft = ComposerDraft()) }
            ComposerEvent.Stop -> { pressed += "Stop"; state = state.copy(busy = false) }
            else -> pressed += "$event"
        }
    }

    private fun show() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                opening = rememberComposerOpening()
                Box(Modifier.fillMaxSize().testTag("screen")) { ComposerScreen(state, ::onEvent, voice = voice, opening = opening) }
            }
        }
        composeRule.waitForIdle()
    }

    private fun spot(tag: String): Offset = composeRule.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot.center

    private fun tap(at: Offset) {
        composeRule.onNodeWithTag("screen").performTouchInput { click(at) }
        composeRule.waitForIdle()
    }

    /** Taps [first] twice. The second tap finds [then] on the spot, which takes a tap once it was there for a moment. */
    private fun secondTapWaits(first: String, then: String, before: List<String>, after: List<String>) {
        val at = spot(first)
        tap(at)
        assertEquals(before, pressed)
        val now = composeRule.onNodeWithTag(then).fetchSemanticsNode().boundsInRoot
        assertTrue("$then is on the spot: $now, $at", now.contains(at))
        tap(at)
        assertEquals("the second tap does nothing", before, pressed)
        SystemClock.sleep(500)
        tap(at)
        assertEquals(after, pressed)
    }

    @Test
    fun stopThenDictate() {
        state = state.copy(busy = true)
        show()
        secondTapWaits("composer-stop", "composer-mic", listOf("Stop"), listOf("Stop", "Dictate"))
    }

    /** Another device or the queue starts a turn while the finger is on its way to the microphone. */
    @Test
    fun dictateThenStop() {
        show()
        val at = spot("composer-mic")
        composeRule.runOnIdle { state = state.copy(busy = true) }
        composeRule.waitForIdle()
        tap(at)
        assertEquals(emptyList<String>(), pressed)
        SystemClock.sleep(500)
        tap(at)
        assertEquals(listOf("Stop"), pressed)
    }

    @Test
    fun dictateThenUse() {
        show()
        secondTapWaits("composer-mic", "voice-use", listOf("Dictate"), listOf("Dictate", "Use"))
    }

    @Test
    fun queueThenStop() {
        state = state.copy(busy = true, draft = ComposerDraft("Use 429"))
        show()
        secondTapWaits("composer-send", "composer-stop", listOf("Send"), listOf("Send", "Stop"))
    }

    @Test
    fun useThenSend() {
        voice.phase = VoicePhase.Listening(text = "run the tests")
        show()
        secondTapWaits("voice-use", "composer-send", listOf("Use"), listOf("Use", "Send"))
        assertEquals("", state.draft.text)
    }

    @Test
    fun cancelDictationThenAdd() {
        voice.phase = VoicePhase.Listening()
        show()
        secondTapWaits("voice-cancel", "composer-add", listOf("Cancel dictation"), listOf("Cancel dictation", "OpenAddSheet"))
    }

    @Test
    fun steerSteersAndStopWaitsWhenTheCardClosesUnderTheFinger() {
        state = state.copy(busy = true, canSteer = true, draft = ComposerDraft("Use 429"))
        show()
        composeRule.runOnIdle { opening.open() }
        composeRule.waitForIdle()
        val at = composeRule.onNodeWithTag("composer-steer").fetchSemanticsNode().boundsInRoot.let { Offset(it.right - 20, it.center.y) }
        composeRule.runOnIdle { opening.close() }
        composeRule.waitForIdle()
        assertTrue("Stop is where Steer was", composeRule.onNodeWithTag("composer-stop").fetchSemanticsNode().boundsInRoot.contains(at))
        tap(at)
        assertEquals(emptyList<String>(), pressed)
        composeRule.runOnIdle { opening.open() }
        composeRule.waitForIdle()
        SystemClock.sleep(500)
        tap(at)
        assertEquals(listOf("Steer"), pressed)
    }

    /** The same round button becomes Queue under a finger that is down on Send, and the finger stays long. */
    @Test
    fun aPressOnSendIsNoPressOnQueue() {
        state = state.copy(draft = ComposerDraft("Use 429"))
        show()
        val at = spot("composer-send")
        composeRule.onNodeWithTag("screen").performTouchInput { down(at) }
        composeRule.runOnIdle { state = state.copy(busy = true) }
        composeRule.waitForIdle()
        SystemClock.sleep(500)
        composeRule.onNodeWithTag("screen").performTouchInput { up() }
        composeRule.waitForIdle()
        assertEquals(emptyList<String>(), pressed)
        tap(at)
        assertEquals(listOf("Send"), pressed)
    }
}
