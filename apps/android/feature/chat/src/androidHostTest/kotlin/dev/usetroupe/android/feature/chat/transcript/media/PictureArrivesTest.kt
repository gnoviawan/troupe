package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What moves in the chat when a picture arrives late: nothing that is being read. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class PictureArrivesTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val picture = MutableStateFlow<MediaImageState>(MediaImageState.Loading())
    private var known: Float? = null

    private val loader = object : MediaLoader {
        override suspend fun image(url: String, maxPx: Int): ImageBitmap? = null

        override suspend fun videoInfo(url: String): VideoInfo? = null

        override fun ratio(url: String): Float? = known

        override fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> = picture
    }

    /** Taller than its place was: 3 by 4. */
    private val tall = MediaImageState.Ready(Bitmap.createBitmap(300, 400, Bitmap.Config.ARGB_8888).asImageBitmap())

    private fun prompts(name: String, count: Int) = (1..count).map { TranscriptRow.User(key = "$name$it", messageId = "$name$it", text = "$name $it") }

    private fun show(after: Int) {
        val reply = TranscriptRow.Assistant(key = "a", messageId = "a", markdown = "Over it\n\n![Chart](chart.png)\n\nUnder it")
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader) {
                    Box(Modifier.fillMaxSize()) {
                        ChatTranscriptScreen(
                            state = ChatTranscriptUiState(rows = prompts("Before", BEFORE) + reply + prompts("After", after), place = MediaPlace("host-a", "/work/alpha")),
                            onEvent = {},
                        )
                    }
                }
            }
        }
        composeRule.waitForIdle()
    }

    private val list get() = composeRule.onNode(hasScrollToIndexAction())

    /** Lets go of the end and brings the reply to the top of the list, with [over] of its picture above the edge. */
    private fun readTheReply(over: Dp?) {
        list.performTouchInput { swipeDown() }
        composeRule.waitForIdle()
        list.performScrollToIndex(1 + BEFORE)
        composeRule.waitForIdle()
        if (over == null) return
        val by = with(composeRule.density) { (chart().top + over).toPx() }
        list.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, by) }
        composeRule.waitForIdle()
        assertEquals("the picture reaches over the edge", -over.value, chart().top.value, 1f)
    }

    private fun chart(): DpRect = composeRule.onNodeWithContentDescription("Chart", substring = true).getUnclippedBoundsInRoot()

    private fun topOf(words: String): Float = composeRule.onNodeWithText(words).getUnclippedBoundsInRoot().top.value

    private fun arrives(state: MediaImageState) {
        picture.value = state
        composeRule.waitForIdle()
    }

    @Test
    fun `at the end of the chat the end stays in view`() {
        show(after = 0)
        val page = composeRule.onRoot().getUnclippedBoundsInRoot().height.value
        val before = topOf("Under it")
        arrives(tall)
        assertTrue("the picture is taller now", chart().height > 400.dp)
        assertEquals(before, topOf("Under it"), 1f)
        assertTrue(topOf("Under it") < page)
    }

    @Test
    fun `a line under a picture at the edge stays when the picture gets its height`() {
        show(after = 30)
        readTheReply(over = 60.dp)
        val before = topOf("Under it")
        arrives(tall)
        assertTrue("the picture is taller now", chart().height > 400.dp)
        assertEquals(before, topOf("Under it"), 1f)
    }

    @Test
    fun `it also stays when the picture is missing and is written later`() {
        show(after = 30)
        readTheReply(over = 60.dp)
        val before = topOf("Under it")
        arrives(MediaImageState.Failed(MediaFailure.NotFound))
        assertEquals("missing", before, topOf("Under it"), 1f)
        arrives(tall)
        assertEquals("written", before, topOf("Under it"), 1f)
    }

    @Test
    fun `what stands above a picture in view does not move`() {
        show(after = 30)
        readTheReply(over = null)
        val before = topOf("Over it")
        arrives(tall)
        assertTrue("the picture is taller now", chart().height > 400.dp)
        assertEquals(before, topOf("Over it"), 0.5f)
    }

    @Test
    fun `a picture seen before has its place at once`() {
        known = 0.75f
        picture.value = MediaImageState.Loading(known)
        show(after = 30)
        readTheReply(over = null)
        val before = listOf("Over it", "Under it").map(::topOf)
        arrives(tall)
        assertEquals(before, listOf("Over it", "Under it").map(::topOf))
    }

    @Test
    fun `a picture of a computer that is away keeps its place until it comes`() {
        known = 0.75f
        picture.value = MediaImageState.Loading(known)
        show(after = 30)
        readTheReply(over = null)
        val before = listOf("Over it", "Under it").map(::topOf)
        listOf(MediaImageState.Failed(MediaFailure.Away), MediaImageState.Loading(known), tall).forEach {
            arrives(it)
            assertEquals("$it", before, listOf("Over it", "Under it").map(::topOf))
        }
    }

    private companion object {
        const val BEFORE = 12
    }
}
