package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.HeaderAction
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The header of the four tabs: what it says in each state, and its pictures. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ScopeHeaderTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val long = ScopeUi(
        title = "customer-portal-web-frontend-monorepo-v2",
        computer = "Workstation in the back office by the window",
        link = ScopeLink.Reconnecting,
        branch = "chat/fix-footer-overlap-on-login-and-signup-pages-small-phones",
    )

    private val states = listOf(
        ScopeUi("All chats", "Studio"),
        ScopeUi("troupe-web", "Studio", branch = "main"),
        ScopeUi("troupe-web", "Studio", ScopeLink.Connecting, branch = "main"),
        ScopeUi("troupe-web", "Studio", ScopeLink.Reconnecting, branch = "main"),
        ScopeUi("troupe-web", "Studio", ScopeLink.Offline, since = "14:02", branch = "main"),
        ScopeUi("All chats", "Studio", ScopeLink.Offline),
        ScopeUi("Quick chats", "Studio", ScopeLink.NeedsYou),
        ScopeUi("All chats", "Studio", ScopeLink.NotAllowed),
        ScopeUi("No project"),
        long,
    )

    /** What large text has the least room for, the longest first. */
    private val crowded = listOf(
        long,
        long.copy(link = ScopeLink.Offline, since = "yesterday"),
        long.copy(link = ScopeLink.NotAllowed),
        long.copy(link = ScopeLink.Online),
        ScopeUi("troupe-web", "Studio", ScopeLink.Offline, since = "14:02", branch = "main"),
    )

    private fun pictures(name: String, dark: Boolean = true, fontScale: Float = 1f, scopes: List<ScopeUi> = states) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                    Column(Modifier.fillMaxWidth().background(TroupeTheme.colors.background)) {
                        scopes.forEach { scope ->
                            ScopeHeader(scope, onOpen = {}) {
                                HeaderAction(TroupeIcons.Search, "Search", onClick = {})
                                HeaderAction(TroupeIcons.MoreHorizontal, "More", onClick = {})
                            }
                        }
                    }
                }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    @Test
    fun dark() = pictures("scope_header_dark")

    @Test
    fun light() = pictures("scope_header_light", dark = false)

    @Test
    @Config(qualifiers = "w412dp-h1700dp-xxhdpi")
    fun largeText() = pictures("scope_header_200", fontScale = 2f)

    @Test
    @Config(qualifiers = "w320dp-h800dp-xxhdpi")
    fun smallPhone150() = pictures("scope_header_320_150", fontScale = 1.5f, scopes = crowded)

    @Test
    @Config(qualifiers = "w320dp-h800dp-xxhdpi")
    fun smallPhone200() = pictures("scope_header_320_200", fontScale = 2f, scopes = crowded)

    @Test
    @Config(qualifiers = "w360dp-h915dp-xxhdpi")
    fun narrow() = pictures("scope_header_360")

    @Test
    fun theWholeHeaderIsOneButtonThatSaysTheChoiceAndTheLink() {
        var opened = 0
        composeRule.setContent { TroupeTheme { ScopeHeader(ScopeUi("troupe-web", "Studio", ScopeLink.Offline, "14:02", "main"), onOpen = { opened++ }) } }
        composeRule.onNodeWithContentDescription("troupe-web. Studio, offline since 14:02, branch main. Change")
            .assertHeightIsAtLeast(48.dp)
            .performClick()
        assertEquals(1, opened)
    }

    @Test
    fun aDropIsReadOutWhereverTheReaderIs() {
        var link by mutableStateOf(ScopeLink.Online)
        composeRule.setContent { TroupeTheme { ScopeHeader(ScopeUi("All chats", "Studio", link), onOpen = {}) } }
        val header = composeRule.onNode(hasClickAction())
        header.assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.LiveRegion))
        link = ScopeLink.Reconnecting
        header.assert(SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite))
        header.assertContentDescriptionEquals("All chats. Studio, reconnecting. Change")
        link = ScopeLink.Online
        header.assertContentDescriptionEquals("All chats. Studio. Change")
        header.assert(SemanticsMatcher.expectValue(SemanticsProperties.LiveRegion, LiveRegionMode.Polite))
    }

    /** Whether [words] are on the screen to their last letter, not behind an ellipsis. */
    private fun saysWhole(words: String): Boolean {
        val layouts = mutableListOf<TextLayoutResult>()
        composeRule.onNodeWithText(words, substring = true, useUnmergedTree = true)
            .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val layout = layouts.single()
        return layout.getLineEnd(layout.lineCount - 1, visibleEnd = true) >= layout.layoutInput.text.text.indexOf(words) + words.length
    }

    @Test
    @Config(qualifiers = "w320dp-h800dp-xxhdpi")
    fun largeTextNeverCutsWhatTheLinkSays() {
        var shown by mutableStateOf(long to 2f)
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, shown.second)) {
                TroupeTheme {
                    ScopeHeader(shown.first, onOpen = {}) {
                        HeaderAction(TroupeIcons.Search, "Search", onClick = {})
                        HeaderAction(TroupeIcons.MoreHorizontal, "More", onClick = {})
                    }
                }
            }
        }
        for (scale in listOf(1.5f, 2f)) {
            for ((link, words) in listOf(
                ScopeLink.Connecting to "connecting",
                ScopeLink.Reconnecting to "reconnecting",
                ScopeLink.Offline to "offline since yesterday",
                ScopeLink.NeedsYou to "needs you",
                ScopeLink.NotAllowed to "remote access is off",
            )) {
                shown = long.copy(link = link, since = "yesterday") to scale
                composeRule.waitForIdle()
                assertTrue("\"$words\" is cut at $scale", saysWhole(words))
            }
        }
    }

    @Test
    fun largeTextStillSaysWhichComputer() {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TroupeTheme { ScopeHeader(ScopeUi("troupe-web", "Studio", ScopeLink.Offline, "14:02", "main"), onOpen = {}) }
            }
        }
        assertTrue("the name is cut", saysWhole("Studio"))
        assertTrue("the branch is cut", saysWhole("main"))
    }

    @Test
    fun chatsShowsTheFilterAndTheOtherTabsTheProject() {
        val home = ShellSamples.home()
        assertEquals(ScopeUi("All chats", "Studio"), home.scope(Tab.Chats))
        assertEquals(ScopeUi("troupe-web", "Studio", branch = "main"), home.scope(Tab.Files))
        assertEquals(ScopeUi("Quick chats", "Studio"), home.copy(filter = ChatFilter.Quick).scope(Tab.Chats))
        val picked = home.copy(filter = ChatFilter.Project(ShellSamples.troupeWeb.id), link = HostLink(ScopeLink.Offline, "14:02"))
        assertEquals(ScopeUi("troupe-web", "Studio", ScopeLink.Offline, "14:02", "main"), picked.scope(Tab.Chats))
        assertEquals(ScopeUi("No project", "Studio"), home.copy(project = null).scope(Tab.Terminal))
    }
}
