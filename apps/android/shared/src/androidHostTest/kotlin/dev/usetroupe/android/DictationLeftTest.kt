package dev.usetroupe.android

import android.Manifest
import android.content.ComponentName
import android.content.IntentFilter
import android.os.Bundle
import android.os.SystemClock
import android.speech.RecognitionService
import android.speech.SpeechRecognizer
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.drafts.FileDraftStore
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.notifications.ChatPlace
import dev.usetroupe.android.notifications.NoticeTaps
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import okio.Path.Companion.toOkioPath
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowSpeechRecognizer

/** The ways out of a composer that listens, through the app's own navigation and the phone's recognizer: the words stay where they were spoken. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class DictationLeftTest {
    @get:Rule
    val composeRule = createComposeRule()

    @get:Rule
    val disk = TemporaryFolder()

    private val scope = CoroutineScope(Dispatchers.Main.immediate)
    private val taps = NoticeTaps()
    private val ws = FakeWorkspace().apply { listOf("c2", "c3").forEach { live(it) } }
    private val sessions = FakeSessions(ws)
    private var back: () -> Unit = {}
    private lateinit var app: AppRoutesScreenshotTest.App
    private lateinit var drafts: DraftKeeper

    @After
    fun closed() = scope.cancel()

    private fun start() {
        val phone = RuntimeEnvironment.getApplication()
        val recognizer = ComponentName(phone, "TestRecognitionService")
        shadowOf(phone.packageManager).addServiceIfNotPresent(recognizer)
        shadowOf(phone.packageManager).addIntentFilterForService(recognizer, IntentFilter(RecognitionService.SERVICE_INTERFACE))
        shadowOf(phone).grantPermissions(Manifest.permission.RECORD_AUDIO)
        drafts = DraftKeeper(FileDraftStore(disk.root.toOkioPath(), io = Dispatchers.Main.immediate), scope)
        app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), sessions, drafts = drafts)
        composeRule.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher::onBackPressed
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {}, noticeTaps = taps)
            }
        }
        composeRule.waitForIdle()
    }

    private fun open(chatId: String) {
        app.vms.shell.onEvent(ShellEvent.SelectChat(chatId))
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }

    private fun type(text: String) {
        app.vms.chat.onComposer(ComposerEvent.DraftChanged(ComposerDraft(text)))
        composeRule.waitForIdle()
    }

    /** A button that has just taken another one's place takes no tap yet. */
    private fun tap(button: String) {
        SystemClock.sleep(500)
        composeRule.onNodeWithContentDescription(button).performClick()
        composeRule.waitForIdle()
    }

    private fun say(words: String) {
        tap("Dictate")
        // It first asks the recognizer which languages it has, for a moment.
        composeRule.mainClock.advanceTimeBy(1_000)
        composeRule.waitForIdle()
        shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer()).triggerOnPartialResults(
            Bundle().apply { putStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION, arrayListOf(words)) },
        )
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("voice-words", useUnmergedTree = true).assertIsDisplayed()
    }

    private fun goBack() {
        composeRule.runOnUiThread { back() }
        composeRule.waitForIdle()
    }

    private val field get() = app.vms.chat.composer.value.draft.text
    private val homeField get() = app.vms.launcher.state.value.draft.text

    /** The draft of [chatId] as the next start of the app finds it. */
    private fun onDisk(chatId: String): String {
        composeRule.runOnUiThread { drafts.flush() }
        composeRule.waitForIdle()
        return runBlocking { FileDraftStore(disk.root.toOkioPath(), io = Dispatchers.Unconfined).read(DraftKey.Chat(Fixtures.HOST_A, chatId))?.text.orEmpty() }
    }

    /** Speaks into a chat that has words, does [leaves], and finds all of them in that chat and nowhere else. */
    private fun keepsThemWhenItIsLeftBy(leaves: ShellEvent) {
        start()
        open("c3")
        type("for the other chat")
        open("c2")
        type("look at")
        say("the footer")
        app.vms.shell.onEvent(leaves)
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        listensNoMore()
        assertEquals("not in Home's composer", "", homeField)
        assertEquals("look at the footer", onDisk("c2"))
        assertEquals("for the other chat", onDisk("c3"))
        assertEquals("never sent", emptyList<Any>(), ws.submitted)
    }

    private fun listensNoMore() {
        composeRule.onNodeWithTag("voice-words", useUnmergedTree = true).assertDoesNotExist()
        assertTrue("the microphone is off", shadowOf(ShadowSpeechRecognizer.getLatestSpeechRecognizer()).isDestroyed)
    }

    @Test
    fun backOutOfTheChatKeepsThemInItsDraft() {
        start()
        open("c2")
        type("look at")
        say("the footer")
        goBack()
        composeRule.onNodeWithText("the footer", useUnmergedTree = true).assertIsDisplayed()
        goBack()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        listensNoMore()
        assertEquals("not in Home's composer", "", homeField)

        assertEquals("look at the footer", onDisk("c2"))
        open("c3")
        assertEquals("not in another chat", "", field)
        open("c2")
        assertEquals("look at the footer", field)
        assertEquals("never sent", emptyList<Any>(), ws.submitted)
    }

    @Test
    fun aNotificationThatOpensAnotherChatKeepsThemInTheFirst() {
        start()
        open("c2")
        say("fix the footer")
        taps.tap(ChatPlace(Fixtures.HOST_A, "c3"))
        composeRule.waitForIdle()
        listensNoMore()
        assertEquals("", field)
        assertEquals("", onDisk("c3"))
        assertEquals("fix the footer", onDisk("c2"))
        open("c2")
        assertEquals("fix the footer", field)
    }

    @Test
    fun anotherChatWithADraftOfItsOwnKeepsIt() {
        start()
        open("c3")
        type("for the other chat")
        open("c2")
        type("look at")
        say("the footer")
        open("c3")
        listensNoMore()
        assertEquals("for the other chat", field)
        assertEquals("for the other chat", onDisk("c3"))
        assertEquals("look at the footer", onDisk("c2"))
        open("c2")
        assertEquals("look at the footer", field)
    }

    @Test
    fun aNewTaskKeepsThemInTheChat() = keepsThemWhenItIsLeftBy(ShellEvent.NewTask("p-web"))

    @Test
    fun theFilesOfTheChatKeepThemInIt() = keepsThemWhenItIsLeftBy(ShellEvent.OpenFiles)

    @Test
    fun anArchivedChatKeepsThem() = keepsThemWhenItIsLeftBy(ShellEvent.SetArchived("c2", archived = true))

    @Test
    fun aPageOverTheChatKeepsThemInItsField() {
        start()
        open("c2")
        say("fix the footer")
        app.vms.shell.onEvent(ShellEvent.OpenSettings)
        composeRule.waitForIdle()
        listensNoMore()
        goBack()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
        assertEquals("fix the footer", field)
    }

    @Test
    fun aLinkThatTurnsViewOnlyKeepsThemUntilItMayWriteAgain() {
        start()
        open("c2")
        say("fix the footer")
        composeRule.runOnUiThread { sessions.setLink(LinkState.Connected(write = false)) }
        composeRule.waitForIdle()
        listensNoMore()
        composeRule.runOnUiThread { sessions.setLink(LinkState.Connected(write = true)) }
        composeRule.waitForIdle()
        assertEquals("fix the footer", field)
        composeRule.onNodeWithTag("composer-input", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun anotherTabOrAChatFromHomeKeepsThemOnHome() {
        start()
        app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("look at")))
        composeRule.waitForIdle()
        say("the footer")
        goBack()
        tap("Terminal")
        listensNoMore()
        goBack()
        assertEquals("look at the footer", homeField)

        say("now")
        open("c3")
        listensNoMore()
        assertEquals("", field)
        goBack()
        assertEquals("look at the footer now", homeField)
    }

    @Test
    fun cancelledWordsAreGone() {
        start()
        open("c2")
        type("look at")
        say("the footer")
        tap("Cancel dictation")
        goBack()
        open("c2")
        assertEquals("look at", field)
    }
}
