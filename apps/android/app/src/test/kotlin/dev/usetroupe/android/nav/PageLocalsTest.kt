package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.movableContentOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private val LocalOwner = compositionLocalOf { "the app" }

/** A page is movable content under a provider of its own, as NavDisplay draws it. */
@RunWith(RobolectricTestRunner::class)
class PageLocalsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val page = movableContentOf { }
    private var open by mutableStateOf(true)
    private var after = ""

    @Test
    fun `what follows the pages keeps the locals of the app when a page leaves`() {
        assertEquals("the app", ownerAfterAPageLeft { pages -> OwnLocals(pages) })
    }

    /** Fails once Compose has the fix: then [OwnLocals] and this file can go. */
    @Test
    fun `Compose still leaks the locals of a page that left`() {
        assertEquals("a page", ownerAfterAPageLeft { pages -> pages() })
    }

    private fun ownerAfterAPageLeft(around: @Composable (pages: @Composable () -> Unit) -> Unit): String {
        composeRule.setContent {
            val shown = open
            around { if (shown) CompositionLocalProvider(LocalOwner provides "a page") { page() } }
            after = LocalOwner.current
        }
        composeRule.runOnIdle { assertEquals("the app", after) }
        open = false
        composeRule.waitForIdle()
        return after
    }
}
