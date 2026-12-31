package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** When a finger on a row of Home archives the chat, in the list it scrolls. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class ChatSwipeTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var chats by mutableStateOf(HomeSamples.chats)
    private var canArchive by mutableStateOf(true)
    private val events = mutableListOf<ShellEvent>()

    private fun show(view: HomeView = HomeView.Inbox) = composeRule.setContent {
        TroupeTheme(reducedMotion = true) {
            Box(Modifier.fillMaxSize()) {
                HomeBodyPane(
                    HomeSamples.home(HomeSamples.input(chats).copy(view = view)).body,
                    canArchive = canArchive,
                    onEvent = { event ->
                        events += event
                        if (event is ShellEvent.SetArchived) chats = chats.map { if (it.id == event.chatId) it.copy(archived = event.archived) else it }
                    },
                    onAnswer = { _, _, _ -> },
                )
            }
        }
    }

    private fun touch(title: String = REGEX, gesture: TouchInjectionScope.() -> Unit) {
        composeRule.onNodeWithText(title).performTouchInput(gesture)
        composeRule.waitForIdle()
    }

    /** Moves slowly in small steps, so that at the end only the distance counts. */
    private fun TouchInjectionScope.slowly(x: Float = 0f, y: Float = 0f) = repeat(20) { moveBy(Offset(x.dp.toPx() / 20f, y.dp.toPx() / 20f), delayMillis = 30) }

    private val archivedRegex = listOf<ShellEvent>(ShellEvent.SetArchived("regex", true))

    @Test
    fun aSlowDragPastThePointArchivesAndTheListClosesUp() {
        show()
        val notes = composeRule.onNodeWithText(NOTES).fetchSemanticsNode().boundsInRoot.top
        touch {
            down(center)
            slowly(x = -130f)
            advanceEventTime(300)
            up()
        }
        assertEquals(archivedRegex, events)
        composeRule.onAllNodesWithText(REGEX).assertCountEquals(0)
        assertTrue(composeRule.onNodeWithText(NOTES).fetchSemanticsNode().boundsInRoot.top < notes)
    }

    @Test
    fun aSlowDragThatStopsShortComesBack() {
        show()
        touch {
            down(center)
            slowly(x = -80f)
            advanceEventTime(300)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        composeRule.onNodeWithText(REGEX).assertIsDisplayed()
    }

    @Test
    fun aFlickIsEnough() {
        show()
        touch {
            down(center)
            repeat(4) { moveBy(Offset(-16.dp.toPx(), 0f), delayMillis = 12) }
            up()
        }
        assertEquals(archivedRegex, events)
    }

    @Test
    fun aFingerThatGoesBackArchivesNothing() {
        show()
        touch {
            down(center)
            slowly(x = -150f)
            repeat(6) { moveBy(Offset(16.dp.toPx(), 0f), delayMillis = 16) }
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        composeRule.onNodeWithText(REGEX).assertIsDisplayed()
    }

    @Test
    fun aScrollNeverTurnsIntoASwipe() {
        show()
        touch {
            down(center)
            slowly(y = -60f)
            slowly(x = -200f)
            advanceEventTime(300)
            up()
        }
        touch {
            down(center)
            // Down and to the side at once, as a thumb scrolls.
            slowly(x = -50f, y = -90f)
            slowly(x = -150f)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
    }

    @Test
    fun aScreenReaderGetsTheMenuAndArchiveAsActions() {
        show()
        val actions = composeRule.onNodeWithContentDescription("$REGEX, Claude Code, Quick chat", substring = true).fetchSemanticsNode().config[SemanticsActions.CustomActions]
        assertEquals(listOf("More actions", "Archive"), actions.map { it.label })
        composeRule.runOnUiThread { actions.forEach { it.action() } }
        assertEquals(listOf(ShellEvent.OpenChatMenu("regex")) + archivedRegex, events)
    }

    @Test
    fun aRowGivenBackIsWhereItWasAndCanGoAgain() {
        show()
        val before = composeRule.onNodeWithText(REGEX).fetchSemanticsNode().boundsInRoot
        val away: TouchInjectionScope.() -> Unit = {
            down(center)
            slowly(x = -130f)
            up()
        }
        touch(gesture = away)
        chats = HomeSamples.chats
        composeRule.waitForIdle()
        assertEquals(before, composeRule.onNodeWithText(REGEX).fetchSemanticsNode().boundsInRoot)
        touch(gesture = away)
        assertEquals(archivedRegex + archivedRegex, events)
    }

    @Test
    fun byProjectSwipesToo() {
        show(HomeView.ByProject)
        touch("Add dark mode to settings") {
            down(center)
            slowly(x = -130f)
            up()
        }
        assertEquals(listOf<ShellEvent>(ShellEvent.SetArchived("dark", true)), events)
    }

    @Test
    fun theChatsOfFocusAndTheCardDoNotSwipe() {
        show(HomeView.Focus)
        // The cards scroll under a slow finger, they do not take it for a hold.
        touch("Clean up the build cache") {
            down(center)
            slowly(x = -150f)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        touch {
            down(center)
            slowly(x = -150f)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        composeRule.onNodeWithText(REGEX).assertIsDisplayed()
    }

    @Test
    fun theChatOnTheCardHasItsMenuButNoSwipe() {
        show()
        touch("Clean up the build cache") {
            down(center)
            slowly(x = -150f)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        touch("Clean up the build cache") { longClick() }
        assertEquals(listOf<ShellEvent>(ShellEvent.OpenChatMenu("cache")), events)
    }

    @Test
    fun withoutALayoutOnTheComputerNoRowSwipes() {
        canArchive = false
        show()
        touch {
            down(center)
            slowly(x = -150f)
            up()
        }
        assertEquals(emptyList<ShellEvent>(), events)
        touch { longClick() }
        assertEquals(listOf<ShellEvent>(ShellEvent.OpenChatMenu("regex")), events)
    }

    private companion object {
        const val REGEX = "Quick question about regex"
        const val NOTES = "Write the release notes"
    }
}
