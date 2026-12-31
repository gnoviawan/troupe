package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.transcript.media.DataUrlMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.MediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.MediaPlace
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import org.junit.Before
import org.junit.Rule

/** One reply in a chat, with cards on. */
abstract class CardsTestBase {
    @get:Rule
    val rule = createComposeRule()

    internal val sent = mutableListOf<String>()
    internal val events = mutableListOf<TranscriptEvent>()

    internal var reply by mutableStateOf("")
    internal var streaming by mutableStateOf(false)

    /** The replies before it. */
    internal var older by mutableStateOf(emptyList<String>())

    /** What came after it. */
    internal var newer by mutableStateOf(emptyList<TranscriptRow>())

    internal val store = CardStore(compute = Dispatchers.Unconfined, clock = { rule.mainClock.currentTime / 1000.0 })

    /** The setting. */
    internal var on by mutableStateOf(true)

    /** Whether the chat is on screen, or the reader is somewhere else in the app. */
    internal var inChat by mutableStateOf(true)

    /** What is under the chat. */
    internal var composer by mutableStateOf<@Composable () -> Unit>({})

    /** What fetches its pictures, and the folder they are named from. */
    internal var loader: MediaLoader = DataUrlMediaLoader
    internal var place: MediaPlace? = null

    @Before
    fun fixedLocale() = Locale.setDefault(Locale.US)

    /** The project's tools, once a test has some. */
    internal var tools: CardTools? = null

    internal fun sample(name: String): String = checkNotNull(javaClass.getResource("/cards/$name.md")) { name }.readText()

    internal fun show(markdown: String, dark: Boolean = true) {
        reply = markdown
        var calls: CardToolCalls? = null
        val hooks = CardHooks(
            store,
            chat = "host/chat",
            onSend = { sent += it },
            onReads = { _, reads -> calls?.read("host/chat", reads) },
            onCall = { ask, then -> calls?.call("host/chat", ask, then) },
        )
        rule.setContent {
            // Outside the chat, as the app keeps it.
            val scope = rememberCoroutineScope()
            calls = remember { tools?.let { CardToolCalls(store, it, scope) } }
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalCardHooks provides hooks.takeIf { on }, LocalMediaLoader provides loader) {
                    SheetLayer(Modifier.background(TroupeTheme.colors.terminalBg)) {
                        if (inChat) {
                            ChatTranscriptScreen(
                                state = ChatTranscriptUiState(
                                    rows = older.mapIndexed { n, text -> TranscriptRow.Assistant(key = "o$n", messageId = "o$n", markdown = text) } + listOf(
                                        TranscriptRow.User(key = "u1", messageId = "u1", text = "Show me."),
                                        TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = reply, streaming = streaming, lastReply = true),
                                    ) + newer,
                                    place = place,
                                ),
                                onEvent = { events += it },
                                agentWork = {},
                                composer = { composer() },
                            )
                        }
                    }
                }
            }
        }
        rule.waitForIdle()
    }
}
