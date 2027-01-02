package dev.usetroupe.android.nav

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.navigation3.ui.NavDisplay
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.Tab
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private const val FRAMES = 45

private val LocalFrame = staticCompositionLocalOf { 0 }

/**
 * The real NavDisplay, with something after it that asks for its lifecycle, as the sheets of the app do.
 * A local over both changes in every frame, so also in the one in which the page that closed is taken out.
 * In the app that local is the look of the projects, which comes when the computer is known.
 */
@RunWith(RobolectricTestRunner::class)
class PageLocalsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val stack = mutableStateOf(listOf(Route.TabRoot(Tab.Chats), ChatsRoute.Chat("c1")))
    private var frame by mutableIntStateOf(0)

    /** The frames in which what follows the pages had the lifecycle of a page. */
    private val strange = mutableListOf<Int>()

    @Test
    fun `what follows the pages keeps the lifecycle of the app when a page closes`() {
        closeAPage { pages -> OwnLocals(pages) }
        assertEquals(emptyList<Int>(), strange)
    }

    /** Fails once Compose has the fix: then [OwnLocals] and this file can go. */
    @Test
    fun `without OwnLocals it gets the one of the page`() {
        closeAPage { pages -> pages() }
        assertTrue("Compose has the fix: remove OwnLocals", strange.isNotEmpty())
    }

    private fun closeAPage(around: @Composable (pages: @Composable () -> Unit) -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                val app = LocalLifecycleOwner.current
                CompositionLocalProvider(LocalFrame provides frame) {
                    Box(Modifier.fillMaxSize()) {
                        val motion = rememberNavMotion()
                        around {
                            NavDisplay(
                                backStack = stack.value,
                                entryDecorators = rememberScreenDecorators(),
                                transitionSpec = motion.change,
                                popTransitionSpec = motion.change,
                                predictivePopTransitionSpec = motion.swipeBack,
                                onBack = { },
                                entryProvider = { route -> routeEntry(route) { Box(Modifier.fillMaxSize()) } },
                            )
                        }
                        val now = LocalFrame.current
                        if (LocalLifecycleOwner.current !== app) strange += now
                    }
                }
            }
        }
        composeRule.waitForIdle()
        composeRule.mainClock.autoAdvance = false
        stack.value = stack.value.take(1)
        repeat(FRAMES) {
            frame++
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
        }
        composeRule.waitForIdle()
    }
}
