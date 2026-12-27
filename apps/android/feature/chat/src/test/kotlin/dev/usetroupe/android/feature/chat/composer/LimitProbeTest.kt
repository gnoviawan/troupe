package dev.usetroupe.android.feature.chat.composer

import android.view.View
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.work.BackTopBar
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.WorkFakes
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Whatever an agent asks and however little room there is, the buttons that answer it and the input
 * are whole on the screen. The chat is laid out as the app does it, one dp to a pixel.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h1200dp-mdpi")
class LimitProbeTest {
    @get:Rule
    val composeRule = createComposeRule()

    /** [height] is what a person sees: the window is taller by the keyboard when that is open. */
    private data class Room(val width: Int, val height: Int, val text: Float, val keyboard: Boolean)

    /** [buttons] must be whole in every room, outside whatever scrolls, by the words a screen reader says. */
    private data class Ask(
        val name: String,
        val composer: ComposerUiState,
        val buttons: List<String>,
        val work: ChatWorkUiState = WorkFakes.liveTurn.state,
        val listening: VoicePhase.Listening? = null,
    )

    private val rooms = listOf(300, 420, 640, 915).flatMap { height ->
        listOf(360, 412).flatMap { width ->
            (if (height < 640) listOf(1f, 1.3f) else listOf(1f, 1.3f, 2f)).flatMap { text ->
                listOf(false, true).map { Room(width, height, text, keyboard = it) }
            }
        }
    }

    private var room by mutableStateOf(rooms.first())
    private var ask by mutableStateOf(Ask("nothing", ComposerFakes.working, emptyList()))
    private lateinit var view: View

    @OptIn(ExperimentalLayoutApi::class)
    private fun chat() = composeRule.setContent {
        view = LocalView.current
        CompositionLocalProvider(LocalDensity provides Density(1f, room.text)) {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                    Column(Modifier.requiredSize(room.width.dp, (room.height + if (room.keyboard) KEYBOARD else 0).dp)) {
                        BackTopBar(title = "Fix footer overlap on login", subtitle = "troupe-web · main", onBack = {})
                        ChatWorkScreen(ask.work.copy(stripHidden = room.keyboard), onEvent = {}, modifier = Modifier.weight(1f)) { strip ->
                            ChatTranscriptScreen(
                                state = TranscriptFakes.LoginTestReply,
                                onEvent = {},
                                modifier = Modifier.consumeWindowInsets(WindowInsets.ime),
                                composer = {
                                    val listening = ask.listening
                                    if (listening == null) {
                                        ChatComposer(ask.composer, onEvent = {}, dock = strip)
                                    } else {
                                        ChatComposer(ask.composer, onEvent = {}, dock = strip, voice = StaticVoiceInput(listening))
                                    }
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    private fun signature() = composeRule.onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes()
        .filter { it.layoutInfo.isPlaced }.map { it.words().take(40) + " " + it.boundsInRoot }

    private fun check(vararg asks: Ask) {
        composeRule.mainClock.autoAdvance = false
        chat()
        rooms.forEach { next ->
            asks.forEach { asked ->
                System.out.println("PROBE start ${asked.name} in $next")
                System.out.flush()
                room = next
                ask = asked
                composeRule.runOnUiThread {
                    ViewCompat.dispatchApplyWindowInsets(
                        view,
                        WindowInsetsCompat.Builder()
                            .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, if (next.keyboard) KEYBOARD else 0))
                            .setVisible(WindowInsetsCompat.Type.ime(), next.keyboard).build(),
                    )
                }
                repeat(60) { composeRule.mainClock.advanceTimeByFrame() }
                val seen = List(4) { composeRule.mainClock.advanceTimeByFrame(); signature() }
                if (seen.toSet().size > 1) {
                    System.out.println("PROBE MOVES ${asked.name} in $next")
                    seen.zipWithNext().forEach { (a, b) -> System.out.println("  - ${a - b.toSet()}\n  + ${b - a.toSet()}") }
                }
            }
        }
    }

    private fun problems(): List<String> {
        val nodes = composeRule.onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }
        val tappable = nodes.filter { SemanticsActions.OnClick in it.config }
        val pinned = tappable.filterNot { it.scrolls() }
        val own = if (ask.listening == null) listOf("Add to chat", "Cancel turn") else listOf("Cancel dictation", "Use dictated text")
        val wanted = (ask.buttons + own).mapNotNull { words ->
            val button = pinned.firstOrNull { it.words().startsWith(words) }
            when {
                button == null -> "no \"$words\""
                button.size.height < 32 || !button.whole() -> "\"$words\" is cut: ${button.place()}"
                else -> null
            }
        }
        val input = nodes.firstOrNull { SemanticsActions.SetText in it.config && it.words() == "Message" }
        val typing = ask.listening == null
        val field = if (typing && (input == null || input.size.height < 24 || !input.whole())) listOf("the input is cut: ${input?.place()}") else emptyList()
        val others = pinned.filter { !it.whole() }.map { "\"${it.words()}\" is cut: ${it.place()}" }
        val covered = pinned.filter { button -> ask.buttons.any { button.words().startsWith(it) } }.flatMap { button ->
            pinned.filter { it.id != button.id && it.place().deflate(1f).overlaps(button.place()) }.map { "\"${button.words()}\" shares its place with \"${it.words()}\"" }
        }
        return (wanted + field + others + covered).distinct()
    }

    private fun SemanticsNode.words(): String =
        (config.getOrNull(SemanticsProperties.ContentDescription) ?: config.getOrNull(SemanticsProperties.Text)?.map { it.text }).orEmpty().joinToString(" ")

    private fun SemanticsNode.place() = Rect(positionInRoot, size.toSize())

    /** Nothing cuts it: not the edge of the screen, the keyboard, or what is around it. */
    private fun SemanticsNode.whole(): Boolean {
        val place = place()
        val seen = boundsInRoot
        return place.left >= -1 && place.top >= -1 && place.right <= room.width + 1 && place.bottom <= room.height + 1 &&
            seen.width >= place.width - 1 && seen.height >= place.height - 1
    }

    private fun SemanticsNode.scrolls() = generateSequence(parent) { it.parent }.any { SemanticsProperties.VerticalScrollAxisRange in it.config || SemanticsProperties.HorizontalScrollAxisRange in it.config }

    @Test
    fun aUsageLimit() {
        fun ask(name: String, state: ComposerUiState, way: String) = Ask(name, state.copy(busy = true), listOf(way, "Other agent"))
        val files = ComposerDraft(attachments = MenuFakes.attachments.draft.attachments)
        check(
            ask("a limit", ComposerFakes.limitReached, "Go on with Personal"),
            ask("a limit with an email for a name", ComposerFakes.limitLongName, "Go on with a.very"),
            ask("a limit over files", ComposerFakes.limitReached.copy(draft = files), "Go on with Personal"),
        )
    }

    private companion object {
        const val KEYBOARD = 280
    }
}
