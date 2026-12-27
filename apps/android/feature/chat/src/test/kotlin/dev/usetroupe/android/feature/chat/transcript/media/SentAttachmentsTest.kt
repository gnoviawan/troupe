package dev.usetroupe.android.feature.chat.transcript.media

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SentMedia
import dev.usetroupe.android.core.data.composer.editableAttachments
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.feature.chat.composer.ComposerScreen
import dev.usetroupe.android.feature.chat.composer.MenuFakes
import dev.usetroupe.android.feature.chat.composer.NewChatLauncherScreen
import dev.usetroupe.android.feature.chat.composer.reduce
import dev.usetroupe.android.feature.chat.composer.rememberComposerOpening
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.transcript.TranscriptOverlayBox
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a sent message shows besides its words, and what a tap on it opens, here and in the composer. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class SentAttachmentsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val loader by lazy {
        object : MediaLoader {
            private val pictures = mapOf(
                "https://example.test/wide.png" to gradient(0xFFFFD36E, 0xFFB45309, 1200, 800),
                "https://example.test/tall.png" to gradient(0xFF0F3D33, 0xFF6EE7B7, 600, 1300),
                "https://example.test/sky.png" to gradient(0xFFE5E7EB, 0xFF1D4ED8, 900, 900),
            )

            override suspend fun image(url: String, maxPx: Int): ImageBitmap? = pictures[url] ?: InstantMediaLoader.image(url, maxPx)

            override suspend fun videoInfo(url: String): VideoInfo? = null
        }
    }

    private fun image(name: String) = SentAttachment.Image("Image", SentMedia.url("https://example.test/$name.png"))
    private val wide = image("wide")
    private val tall = image("tall")
    private val sky = image("sky")
    private val broken = SentAttachment.Image("beach.heic", SentMedia.url("https://example.test/gone.png"))
    private val log = SentAttachment.TextFile("console-log.txt", "TypeError: token is undefined\n    at refresh (auth.ts:42)")
    private val report = SentAttachment.File("quarterly report with a long name.pdf", "application/pdf")

    private fun sent(text: String, vararg attachments: SentAttachment, key: String = "u1", pending: Boolean = false) =
        TranscriptRow.User(key = key, messageId = key, text = text, attachments = attachments.toList(), pending = pending)

    private fun chat(vararg rows: TranscriptRow, dark: Boolean = true, fontScale: Float = 1f) {
        val state = ChatTranscriptUiState(rows = rows.toList(), hero = TranscriptFakes.MarkdownCode.hero, editEnabled = true)
        composeRule.setContent {
            val density = LocalDensity.current
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader, LocalDensity provides Density(density.density, fontScale)) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
                        ChatTranscriptScreen(state = state, onEvent = {}, composer = {})
                    }
                }
            }
        }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/sent/$name.png")
    }

    private val reply = TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = "The button overlaps the footer on small screens.")

    @Test
    fun onePhotoWithWords() {
        chat(sent("What is wrong on this screen?", wide), reply)
        capture("one-dark")
    }

    @Test
    fun onePhotoWithWordsLight() {
        chat(sent("What is wrong on this screen?", wide), reply, dark = false)
        capture("one-light")
    }

    @Test
    fun severalPhotosAndFiles() {
        chat(sent("Compare these with the report", wide, tall, sky, wide, log, report), reply)
        capture("several-dark")
    }

    @Test
    fun photosAloneHaveNoEmptyBubble() {
        chat(sent("", tall), sent("", wide, sky, key = "u2"), sent("", broken, key = "u3"))
        composeRule.onAllNodesWithText("").assertCountEquals(0)
        composeRule.onNodeWithContentDescription("File beach.heic, HEIC").assertExists()
        capture("alone-dark")
    }

    @Test
    fun aBrokenPhotoAmongOthersIsItsFileCard() {
        chat(sent("Compare these", wide, broken, sky), reply)
        composeRule.onNodeWithContentDescription("File beach.heic, HEIC").assertExists()
        composeRule.onNodeWithContentDescription("Image, 3 of 3").assertExists()
        capture("one-broken-dark")
    }

    @Test
    fun aTextFileCoversTheChatsHeader() {
        var left = false
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TranscriptOverlayBox(Modifier.background(TroupeTheme.colors.terminalBg)) {
                    Column(Modifier.fillMaxSize()) {
                        Text(
                            "Back to chats",
                            style = TroupeTheme.typography.row,
                            color = TroupeTheme.colors.foreground,
                            modifier = Modifier.fillMaxWidth().clickable { left = true }.padding(20.dp),
                        )
                        Box(Modifier.weight(1f)) {
                            ChatTranscriptScreen(
                                state = ChatTranscriptUiState(rows = listOf(sent("Why this error", log), reply), hero = TranscriptFakes.MarkdownCode.hero),
                                onEvent = {},
                                composer = {},
                            )
                        }
                    }
                }
            }
        }
        composeRule.onNodeWithContentDescription("File console-log.txt, TXT").performClick()
        composeRule.onNodeWithText("TypeError: token is undefined", substring = true).assertExists()
        capture("open-text-over-header-dark")

        composeRule.onNodeWithText("Back to chats").performTouchInput { click() }
        composeRule.waitForIdle()
        assertFalse("the header is out of reach", left)
        composeRule.onNodeWithText("TypeError: token is undefined", substring = true).assertDoesNotExist()
    }

    @Test
    fun chipsStandInTheWords() {
        val words = "Use ${PromptToken.Skill("bmad-build").raw} then ${PromptToken.Command("review").raw} on ${PromptToken.File("login.ts", "/w/login.ts").raw} with " +
            "${PromptToken.Tool("browser").raw}, see ${PromptToken.Conversation("Fix the login test", "s1").raw} and ${PromptToken.Context("waitForSession()", "ts").raw}"
        chat(sent(words, sky, report), reply)
        capture("chips-dark")
    }

    @Test
    fun largeType() {
        chat(sent("What is wrong on this screen?", wide, sky, log, report), reply, fontScale = 2f)
        capture("font-2x-dark")
    }

    @Test
    fun onItsWay() {
        chat(sent("What is wrong on this screen?", wide, log, pending = true))
        capture("pending-dark")
    }

    @Test
    fun aPhotoOpensAmongTheMessagesOthersAndCloses() {
        chat(sent("Compare these", log, wide, tall, sky), sent("", wide, key = "u2"))
        composeRule.onNodeWithContentDescription("Image, 2 of 3").performClick()
        composeRule.onNodeWithText("2 of 3").assertExists()
        composeRule.onNodeWithContentDescription("Save").assertExists()
        capture("open-photo-dark")
        composeRule.onNodeWithContentDescription("Close").performClick()
        composeRule.onNodeWithText("2 of 3").assertDoesNotExist()
    }

    @Test
    fun aTextFileOpensToBeRead() {
        chat(sent("Why this error", log), reply)
        composeRule.onNodeWithContentDescription("File console-log.txt, TXT").performClick()
        composeRule.onNodeWithText("TypeError: token is undefined", substring = true).assertExists()
        capture("open-text-dark")
    }

    @Test
    fun aLongPressOnAPhotoOpensTheMessageMenu() {
        chat(sent("", wide), reply)
        composeRule.onNodeWithContentDescription("Image").performTouchInput { longClick() }
        composeRule.onNodeWithText("Edit and resend").assertExists()
        composeRule.onNodeWithText("Copy").assertDoesNotExist()
    }

    @Test
    fun theComposersPhotoAndFileOpenBeforeTheyAreSent() {
        val state = mutableStateOf(MenuFakes.attachments)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) {
                        ComposerScreen(state.value, onEvent = { event -> state.value = state.value.reduce(event) }, opening = rememberComposerOpening(open = true))
                    }
                }
            }
        }
        composeRule.onNodeWithContentDescription("Photo login-error.jpg").performClick()
        composeRule.onNodeWithContentDescription("Close").assertExists()
        composeRule.onNodeWithContentDescription("Save").assertDoesNotExist()
        capture("composer-photo-dark")
        composeRule.onNodeWithContentDescription("Close").performClick()
        composeRule.onNodeWithContentDescription("File console-log.txt").performClick()
        composeRule.onNodeWithText("TypeError: token is undefined").assertExists()
        capture("composer-text-dark")
    }

    @Test
    fun aVideoBackForAnEditOpens() {
        val clip = ContentBlock.ResourceLink(uri = "https://example.test/clip.mp4", name = "clip.mp4", mimeType = "video/mp4")
        val draft = MenuFakes.attachments.draft.copy(attachments = editableAttachments("t1", listOf(clip)))
        val state = mutableStateOf(MenuFakes.attachments.copy(draft = draft))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader) {
                    ComposerScreen(state.value, onEvent = { event -> state.value = state.value.reduce(event) }, opening = rememberComposerOpening(open = true))
                }
            }
        }
        composeRule.onNodeWithContentDescription("File clip.mp4").performClick()
        composeRule.onNodeWithContentDescription("Close").assertExists()
    }

    @Test
    fun newChatOpensItsPhotoToo() {
        val state = mutableStateOf(MenuFakes.a5Ready)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides loader) {
                    NewChatLauncherScreen(state.value, onEvent = { event -> state.value = state.value.reduce(event) }, autoFocus = false)
                }
            }
        }
        composeRule.onNodeWithContentDescription("Photo screen-2.png").performClick()
        composeRule.onNodeWithText("2 of 2").assertExists()
    }

    private fun gradient(top: Long, bottom: Long, width: Int, height: Int): ImageBitmap {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val paint = Paint().apply {
            shader = LinearGradient(0f, 0f, width.toFloat(), height.toFloat(), top.toInt(), bottom.toInt(), Shader.TileMode.CLAMP)
        }
        Canvas(bitmap).drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
        return bitmap.asImageBitmap()
    }
}
