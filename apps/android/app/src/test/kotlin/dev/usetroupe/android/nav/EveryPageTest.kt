package dev.usetroupe.android.nav

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescriptionExactly
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.AppRoutesScreenshotTest
import dev.usetroupe.android.core.design.PAGE_HEADER
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.ConnectorComputer
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.LINEAR
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.FakeTerminalHub
import dev.usetroupe.android.ui.FakeTerminalPort
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every page of the app has the one header, one way back, and says "computer" where the code says host. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class EveryPageTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val scope = CoroutineScope(Dispatchers.Main.immediate + SupervisorJob())

    @After
    fun tearDown() = scope.cancel()

    /** The first pages, which nothing lies under. */
    private val roots = Tab.entries.map { Route.TabRoot(it) } + listOf(HostsRoute.SignIn, HostsRoute.NoHosts, HostsRoute.Paired)

    private val pages = listOf(
        HostsRoute.AddHost,
        HostsRoute.ScanQr,
        HostsRoute.PairingCode,
        HostsRoute.Computers,
        HostsRoute.Computer(Fixtures.HOST_A),
        HostsRoute.Devices,
        HostsRoute.AddDevice,
        ChatsRoute.Search,
        ChatsRoute.Chat("c1"),
        ChatsRoute.Starting("new:t1"),
        ChatsRoute.Subagent(WorkFixtures.CHAT, WorkFixtures.DISPATCH),
        ChatsRoute.Diff(WorkFixtures.CHAT, WorkFixtures.SETTINGS),
        TerminalRoute.TerminalSession("t-1"),
        TerminalRoute.TerminalSnapshots,
        FilesRoute.FileView("${WorkFixtures.CWD}/README.md"),
        FilesRoute.FileSearch,
        FilesRoute.GitDiff("README.md", staged = false),
        FilesRoute.GitHistory,
        FilesRoute.Commit("c0ffee0000000000000000000000000000000000"),
        FilesRoute.CommitDiff("c0ffee0000000000000000000000000000000000", "README.md"),
        GithubRoute.GithubItem("pr", 128),
        GithubRoute.GithubChecks(128),
        SettingsRoute.Settings,
        SettingsRoute.Notifications,
        SettingsRoute.Account,
        SettingsRoute.About,
        SettingsRoute.Skills,
        SettingsRoute.Projects,
        SettingsRoute.Project("p-web"),
        SettingsRoute.Agents,
        SettingsRoute.Accounts,
        SettingsRoute.Subagents,
        SettingsRoute.Connectors,
        SettingsRoute.Connector("id-linear"),
        SettingsRoute.ConnectorAddress("id-linear"),
        SettingsRoute.ConnectorCatalog,
        SettingsRoute.ConnectorLink,
    )

    @Test
    fun oneHeaderOneWayBackAndNoHost() = walk("dark")

    @Test
    fun oneHeaderOneWayBackAndNoHostLight() = walk("light")

    private fun walk(theme: String) {
        // The first moment of a cold start, before the app knows where it starts.
        val headerless = setOf(HostsRoute.Loading::class.java)
        assertEquals("a screen that is not walked", emptySet<Class<*>>(), Route.screens.map { it.type.java }.toSet() - (roots + pages).map { it::class.java }.toSet() - headerless)
        val app = app()
        var route by mutableStateOf<Route>(roots.first())
        composeRule.setContent {
            TroupeTheme(dark = theme == "dark", reducedMotion = true) {
                val nav = rememberAppNav(app.vms.hosts.gate)
                val context = LocalContext.current
                val scope = remember(nav) { NavScope(app.vms, nav, context, openUrl = {}, scanPreview = { modifier, _, _ -> Box(modifier) }) }
                key(route) {
                    LaunchedEffect(Unit) {
                        app.vms.chat.show(route.chatOnScreen)
                        app.vms.shell.setChatOnScreen(route.chatOnScreen)
                    }
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { Page(scope, route) }
                }
            }
        }
        val wrong = (roots + pages).flatMapIndexed { i, page ->
            route = page
            composeRule.waitForIdle()
            val name = Route.encode(page).substringBefore(':') + (page as? Route.TabRoot)?.tab?.name.orEmpty()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/every_page/${"%02d".format(i)}-$name-$theme.png")
            val headers = count(hasTestTag(PAGE_HEADER), unmerged = true)
            val backs = count(hasContentDescriptionExactly("Back") and hasClickAction())
            listOfNotNull(
                "$page has $headers headers".takeIf { headers != 1 },
                "$page has $backs ways back".takeIf { backs != if (page in roots) 0 else 1 },
            ) + words().filter { HOST.containsMatchIn(it) }.map { "$page says: $it" }
        }
        assertEquals(emptyList<String>(), wrong)
    }

    private fun count(what: SemanticsMatcher, unmerged: Boolean = false) = composeRule.onAllNodes(what, useUnmergedTree = unmerged).fetchSemanticsNodes().size

    /** Everything a person reads or hears on the page. */
    private fun words(): List<String> =
        composeRule.onAllNodes(SemanticsMatcher("any") { true }, useUnmergedTree = true).fetchSemanticsNodes().flatMap { it.words() }

    private fun SemanticsNode.words(): List<String> =
        config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
            config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
            listOfNotNull(config.getOrNull(SemanticsProperties.StateDescription), config.getOrNull(SemanticsProperties.EditableText)?.text)

    private fun app(): AppRoutesScreenshotTest.App {
        val workspace = ConnectorComputer(LINEAR).on(Fixtures.HOST_A, scope).apply {
            live("c1")
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript())
        }
        val terminals = FakeTerminalHub().apply { sets.value = mapOf("p-web" to listOf(FakeTerminalHub.entry("t-1", "p-web"))) }
        return AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            FakeSessions(workspace),
            terminals = FakeTerminalPort(terminals),
        )
    }

    private companion object {
        val HOST = Regex("\\bhosts?\\b", RegexOption.IGNORE_CASE)
    }
}
