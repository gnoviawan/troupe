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
import org.junit.Assert.assertFalse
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

    private fun pictures(name: String, dark: Boolean = true, fontScale: Float = 1f) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                    Column(Modifier.fillMaxWidth().background(TroupeTheme.colors.background)) {
                        listOf(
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
                        ).forEach { scope ->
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
    fun largeText() = pictures("scope_header_200", fontScale = 2f)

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

    @Test
    fun largeTextStillSaysWhichComputer() {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                TroupeTheme { ScopeHeader(ScopeUi("troupe-web", "Studio", ScopeLink.Offline, "14:02", "main"), onOpen = {}) }
            }
        }
        val layouts = mutableListOf<TextLayoutResult>()
        composeRule.onNodeWithText("Studio, offline since 14:02 \u00B7 main", useUnmergedTree = true)
            .performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        assertFalse("cut", layouts.single().hasVisualOverflow)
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
