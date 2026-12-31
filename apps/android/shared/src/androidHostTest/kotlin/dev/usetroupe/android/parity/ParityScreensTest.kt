package dev.usetroupe.android.parity

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.AppViewModels
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellViewModel
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The Android half of the PWA parity harness (`tools/parity-android/README.md`). Each test draws
 * one screen from `tools/parity-android/fixture.json` through the real navigation and writes
 * `build/outputs/parity/<name>.png` plus `<name>.bounds.json`: every `testTag` with its box in dp.
 * Screen names match `tools/parity-android/screens.ts`, so the report pairs them with the PWA's.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ParityScreensTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val fixture = ParityFixture.load()

    private inner class App(place: LastPlace = LastPlace()) {
        val places = InMemoryLastPlaceStore(place)
        private val sessions = FakeSessions(fixture.workspace())
        private val hosts = FakeHostsPort(saved = fixture.hosts, signedIn = true)
        private val shell = ShellViewModel(sessions, hosts, places, clock = { fixture.now })
        val vms = AppViewModels(
            hosts = HostsViewModel(hosts, sessions, FakeSignIn(), places, clock = { fixture.now }),
            shell = shell,
            home = HomeViewModel(sessions, shell.state, shell.projectChanges, shell.failures, shell.seen, clock = { fixture.now }, compute = Dispatchers.Main.immediate),
            chat = ChatViewModel(sessions, places, clock = { fixture.now }, compute = Dispatchers.Main.immediate, mediaLoader = mediaOf(sessions)),
            launcher = LauncherViewModel(sessions, compute = Dispatchers.Main.immediate),
            connectors = ConnectorsViewModel(sessions) { _, _, _ -> null },
            settings = SettingsViewModel(
                InMemoryConnectionSettings(),
                hosts,
                sessions,
                InMemoryAppearanceSettings(),
                AboutThisPhone("Pixel 9", "0.1.0-staging"),
            ) { "" },
            files = FilesViewModel(sessions, clock = { fixture.now }),
            github = GithubViewModel(sessions, clock = { fixture.now }),
            terminal = TerminalViewModel(sessions, TerminalPort.None, InMemoryTerminalNotes(), shell.state, clock = { fixture.now }),
            notifications = NotificationsViewModel(Notifications.None, hosts, canAskToUnlock = true),
        )
    }

    private fun chatPlace(chatId: String) = LastPlace(hostId = fixture.activeHostId, chatId = chatId)

    private fun capture(name: String, app: App, dark: Boolean = true, reach: () -> Unit = {}) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        reach()
        composeRule.waitForIdle()
        val out = File("build/outputs/parity").apply { mkdirs() }
        composeRule.onRoot().captureRoboImage(File(out, "$name.png").path)
        File(out, "$name.bounds.json").writeText(boundsJson(name))
    }

    /** Every tagged node on screen, in dp, numbered per tag from the top. */
    private fun boundsJson(name: String): String {
        val density = composeRule.density.density
        val width = 412f
        val height = 915f
        val boxes = composeRule
            .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.TestTag), useUnmergedTree = true)
            .fetchSemanticsNodes()
            .mapNotNull { node ->
                val tag = node.config.getOrNull(SemanticsProperties.TestTag) ?: return@mapNotNull null
                val r = node.boundsInRoot
                val box = Box(tag, r.left / density, r.top / density, r.width / density, r.height / density)
                box.takeIf { it.w > 0f && it.h > 0f && it.x < width && it.y < height && it.x + it.w > 0f && it.y + it.h > 0f }
            }
            .groupBy { it.tag }
            .flatMap { (_, same) -> same.sortedWith(compareBy({ it.y }, { it.x })).withIndex() }
        return buildJsonObject {
            put("screen", name)
            put("side", "android")
            putJsonArray("boxes") {
                boxes.forEach { (index, box) ->
                    addJsonObject {
                        put("tag", box.tag)
                        put("index", index)
                        put("x", box.x)
                        put("y", box.y)
                        put("width", box.w)
                        put("height", box.h)
                    }
                }
            }
        }.toString()
    }

    private data class Box(val tag: String, val x: Float, val y: Float, val w: Float, val h: Float)

    /** Home's composer on the active project, as a starter opens it. */
    private fun App.openComposer() {
        vms.shell.onEvent(ShellEvent.StartFromStarter(""))
        composeRule.waitForIdle()
    }

    @Test
    fun composer() {
        val app = App()
        capture("composer", app) { app.openComposer() }
    }

    @Test
    fun picker() {
        val app = App()
        capture("picker", app) {
            app.openComposer()
            composeRule.onNodeWithTag("agent-picker", useUnmergedTree = true).performClick()
        }
    }

    /** Home, the screen the app opens on (mockup `home`). */
    @Test
    fun shell() = capture("shell", App())

    @Test
    fun chat() = capture("chat", App(chatPlace("c1")))

    @Test
    fun work() = capture("work", App(chatPlace("c2")))

    @Test
    fun hosts() {
        val app = App()
        capture("hosts", app) { app.vms.shell.onEvent(ShellEvent.OpenScope()) }
    }

    @Test
    fun chatLight() = capture("chat-light", App(chatPlace("c1")), dark = false)
}
