package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.ComposeContentTestRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalProseStreaming
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownActions
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock
import kotlinx.coroutines.Dispatchers

/** Draws a program as a reply's card, and keeps what its presses ask of the app. */
internal class CardStage(private val rule: ComposeContentTestRule) {
    val sent = mutableListOf<String>()
    val links = mutableListOf<String>()
    var now = 100.0
    val store = CardStore(compute = Dispatchers.Unconfined, clock = { now })

    fun show(program: String, dark: Boolean = true, fontScale: Float = 1f, streaming: Boolean = false) {
        val hooks = CardHooks(
            store = store,
            chat = "chat",
            onSend = {
                sent += it
                // The next press is no double tap.
                now += 5
            },
        )
        rule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                val sheets = remember { CardSheets() }
                CompositionLocalProvider(
                    LocalDensity provides Density(LocalDensity.current.density, fontScale),
                    LocalCardSheets provides sheets,
                    LocalProseStreaming provides streaming,
                    LocalMarkdownActions provides MarkdownActions(onExternalLink = { links += it }),
                ) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
                        Box(Modifier.verticalScroll(rememberScrollState()).padding(16.dp)) {
                            ReplyCard(MdCodeBlock("openui", program, closed = true), "card", hooks) { CardWords("NOT A CARD") }
                        }
                        CardSheetLayer(sheets)
                    }
                }
            }
        }
        rule.waitForIdle()
    }

    fun node(words: String): SemanticsNodeInteraction = rule.onNodeWithText(words, useUnmergedTree = true)

    fun says(words: String): Boolean = rule.onAllNodesWithText(words, substring = true, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    fun press(words: String) {
        rule.onAllNodesWithText(words)[0].performScrollTo().performClick()
        rule.waitForIdle()
    }

    companion object {
        fun sample(name: String): String = checkNotNull(CardStage::class.java.getResource("/cards/$name.openui")) { "no sample $name" }.readText()
    }
}
