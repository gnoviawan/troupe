package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The menu of a held chat (`home-hold`), what its rows do, the delete question, and the notice after an archive (`home-swipe`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ChatMenuScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ShellEvent>()
    private val floor = ToastFloor()
    private var state by mutableStateOf(held())

    /** Home with its chat [id] held. */
    private fun held(id: String = "dark", change: (HomeChat) -> HomeChat = { it }): ShellUiState = ShellReducer.reduce(
        ShellSamples.home().copy(
            chats = HomeSamples.chats.map { if (it.id == id) change(it) else it },
            projects = HomeSamples.projects,
        ),
        ShellEvent.OpenChatMenu(id),
    )

    private fun screen(dark: Boolean = true, fontScale: Float = 1f) = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = true) {
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, fontScale),
                LocalToastFloor provides floor,
            ) {
                Box(Modifier.fillMaxSize()) {
                    HomeScreen(
                        scope = ScopeUi("All chats", "Studio"),
                        home = HomeSamples.home(HomeSamples.input(state.chats)),
                        onEvent = ::take,
                        onAnswer = { _, _, _ -> },
                        composer = { Box(Modifier.toastFloor()) { ComposerPlace("New task in troupe-web") } },
                        accountInitials = "OC",
                        tabBar = { TroupeTabBar(current = Tab.Chats, attentionCount = 3, onSelect = {}, modifier = Modifier.toastFloor()) },
                        canArchive = state.canPlace,
                    )
                    ShellOverlays(state = state, onEvent = ::take)
                }
            }
        }
    }

    private fun take(event: ShellEvent) {
        events += event
        state = ShellReducer.reduce(state, event)
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/chat-menu/$name.png")
    }

    private fun tap(row: String) = composeRule.onNodeWithText(row).performClick()

    @Test
    fun heldDark() {
        screen()
        capture("home-hold_dark")
    }

    @Test
    fun heldLight() {
        screen(dark = false)
        capture("home-hold_light")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun heldLargeText() {
        screen(fontScale = 2f)
        capture("home-hold_dark-font2")
    }

    @Test
    fun moreTakesThePlaceOfItsRow() {
        state = held { it.copy(hold = ChatHold.Moving) }.let { it.copy(sheet = (it.sheet as ShellSheet.ChatMenu).copy(live = true)) }
        screen()
        composeRule.onAllNodesWithText("Reload chat").assertCountEquals(0)
        tap("More")
        composeRule.onAllNodesWithText("More").assertCountEquals(0)
        listOf("Pin", "Mark as read", "Reload chat", "Copy chat ID", "Close chat", "Delete chat").forEach { composeRule.onNodeWithText(it).assertExists() }
        capture("home-hold-more-moving_dark")
    }

    @Test
    fun aChatThatMovesSaysWhyItCannotBeClosedOrDeleted() {
        state = held { it.copy(hold = ChatHold.Moving) }
        screen()
        composeRule.onNodeWithText("Delete chat").assertIsNotEnabled()
        composeRule.onNodeWithText("This chat is moving to another account.").assertIsDisplayed()
        tap("Delete chat")
        assertTrue(events.isEmpty())
    }

    @Test
    fun deleteAsksFirst() {
        state = ShellReducer.reduce(held(), ShellEvent.RequestDeleteChat("dark"))
        screen()
        capture("delete-confirm_dark")
        composeRule.onNodeWithText("Delete “Add dark mode to settings”?").assertIsDisplayed()
        tap("Cancel")
        assertEquals(listOf<ShellEvent>(ShellEvent.CancelDeleteChat), events)
    }

    @Test
    fun deleteAsksFirstLight() {
        state = ShellReducer.reduce(held(), ShellEvent.RequestDeleteChat("dark"))
        screen(dark = false)
        capture("delete-confirm_light")
        tap("Delete chat")
        assertEquals(listOf<ShellEvent>(ShellEvent.ConfirmDeleteChat), events)
    }

    @Test
    fun aRowIsAboutTheHeldChat() {
        screen()
        tap("Pin")
        assertEquals(listOf<ShellEvent>(ShellEvent.SetPinned("dark", true)), events)
        composeRule.waitForIdle()
        composeRule.onAllNodesWithText("Rename").assertCountEquals(0)
    }

    @Test
    fun renameLeavesNoMenuBehindIt() {
        screen()
        tap("Rename")
        composeRule.onNodeWithText("Rename chat").assertIsDisplayed()
        composeRule.onAllNodesWithText("Pin").assertCountEquals(0)
        capture("rename_dark")
        composeRule.onNode(hasSetTextAction()).performTextReplacement("Dark mode")
        tap("Save")
        composeRule.waitForIdle()
        assertEquals(listOf(ShellEvent.StartRenameChat, ShellEvent.ChangeRenameDraft("Dark mode"), ShellEvent.CommitRenameChat), events)
        assertNull(state.sheet)
        composeRule.onAllNodesWithText("Pin").assertCountEquals(0)
    }

    private fun archived(dark: Boolean, fontScale: Float = 1f) {
        state = held().copy(sheet = null, toast = ShellToast(1, "Archived", error = false, undo = ShellEvent.UndoArchive("regex", "h-studio")))
        screen(dark, fontScale)
        composeRule.mainClock.advanceTimeBy(500)
    }

    @Test
    fun archivedDark() {
        composeRule.mainClock.autoAdvance = false
        archived(dark = true)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/chat-menu/home-swipe_dark.png")
        composeRule.onNodeWithText("Undo").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(listOf(ShellEvent.DismissToast, ShellEvent.UndoArchive("regex", "h-studio")), events)
    }

    @Test
    fun archivedLight() {
        composeRule.mainClock.autoAdvance = false
        archived(dark = false)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/chat-menu/home-swipe_light.png")
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun theNoticeSitsOverTheComposer() {
        composeRule.mainClock.autoAdvance = false
        archived(dark = true, fontScale = 2f)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/chat-menu/home-swipe_dark-font2.png")
        val notice = composeRule.onNodeWithText("Archived").fetchSemanticsNode().boundsInRoot
        val composer = composeRule.onNodeWithText("New task in troupe-web").fetchSemanticsNode().boundsInRoot
        assertTrue("$notice over $composer", notice.bottom < composer.top)
    }
}
