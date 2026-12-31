package dev.usetroupe.android.notifications

import androidx.compose.ui.test.junit4.createComposeRule
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryConnectionSettings
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeSignIn
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.Fixtures.HOST_A
import dev.usetroupe.android.fakes.Fixtures.HOST_B
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.nav.AppViewModels
import dev.usetroupe.android.nav.InMemoryLastPlaceStore
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.ConnectorsViewModel
import dev.usetroupe.android.ui.FilesViewModel
import dev.usetroupe.android.ui.GithubViewModel
import dev.usetroupe.android.ui.HomeViewModel
import dev.usetroupe.android.ui.HostsViewModel
import dev.usetroupe.android.ui.LauncherViewModel
import dev.usetroupe.android.ui.NotificationsViewModel
import dev.usetroupe.android.ui.SettingsViewModel
import dev.usetroupe.android.ui.ShellViewModel
import dev.usetroupe.android.ui.TerminalViewModel
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A tapped notification through the real navigation: at a cold start, while the app runs, and for another computer. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class NoticeTapRouteTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val taps = NoticeTaps()
    private val shown = mutableListOf<String?>()

    /** What notifications take for the chat on screen. */
    private val places = mutableListOf<ChatPlace>()

    /** The last chat is read at once and arrives when this is complete. */
    private var slowDisk: CompletableDeferred<Unit>? = null
    private val sessions = FakeSessions(FakeWorkspace())
    private val hosts = FakeHostsPort(listOf(Fixtures.host(HOST_A, "Studio"), Fixtures.host(HOST_B, "Laptop")), signedIn = true)

    /** The app as it starts with "Fix the flaky login test" on Studio as the last chat shown. */
    private fun start() {
        val lastPlace = InMemoryLastPlaceStore(LastPlace(hostId = HOST_A, chatId = "c1"))
        val hostsVm = HostsViewModel(hosts, sessions, FakeSignIn(), lastPlace, clock = { Fixtures.NOW }, askedFor = { taps.pending.value?.hostId })
        val launcher = LauncherViewModel(sessions, clock = { Fixtures.NOW }, compute = Dispatchers.Main.immediate)
        val shell = ShellViewModel(sessions, hosts, lastPlace, clock = { Fixtures.NOW }, starts = launcher.starts)
        val vms = AppViewModels(
            hosts = hostsVm,
            shell = shell,
            home = HomeViewModel(sessions, shell.state, shell.projectChanges, shell.failures, shell.seen, clock = { Fixtures.NOW }, compute = Dispatchers.Main.immediate),
            chat = ChatViewModel(sessions, lastPlace, clock = { Fixtures.NOW }, compute = Dispatchers.Main.immediate, starts = launcher.starts, mediaLoader = mediaOf(sessions)),
            launcher = launcher,
            connectors = ConnectorsViewModel(sessions) { _, _, _ -> null },
            settings = SettingsViewModel(InMemoryConnectionSettings(), hosts, sessions, InMemoryAppearanceSettings(), AboutThisPhone("Pixel 9", "0.1.0")) { "" },
            files = FilesViewModel(sessions, clock = { Fixtures.NOW }),
            github = GithubViewModel(sessions, clock = { Fixtures.NOW }),
            terminal = TerminalViewModel(sessions, TerminalPort.None, InMemoryTerminalNotes(), shell.state, clock = { Fixtures.NOW }),
            notifications = NotificationsViewModel(Notifications.None, hosts, canAskToUnlock = true),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(
                    vms = vms,
                    lastChat = {
                        val last = lastPlace.load().chatId
                        slowDisk?.await()
                        last
                    },
                    phone = QuietPhone,
                    onExit = {},
                    noticeTaps = taps,
                    onShowing = { chatId ->
                        shown += chatId
                        sessions.activeHostId.value?.let { places += ChatPlace(it, chatId) }
                    },
                )
            }
        }
        composeRule.waitForIdle()
    }

    @Test
    fun aColdStartFromANotificationOpensItsChatAndNotTheLastOne() {
        taps.tap(ChatPlace(HOST_A, "c2"))
        start()
        assertEquals("c2", shown.last())
        assertFalse("the last chat must not flash by", "c1" in shown)
        assertNull(taps.pending.value)
    }

    @Test
    fun aTapWhileTheAppRunsOpensItsChat() {
        start()
        assertEquals("c1", shown.last())
        taps.tap(ChatPlace(HOST_A, "c3"))
        composeRule.waitForIdle()
        assertEquals("c3", shown.last())
    }

    @Test
    fun aColdStartForAnotherComputerConnectsToThatOne() {
        taps.tap(ChatPlace(HOST_B, "c2"))
        start()
        assertEquals(HOST_B, hosts.opened.first())
        assertFalse(HOST_A in hosts.opened)

        sessions.activeHostId.value = HOST_B
        sessions.workspace.value = FakeWorkspace(hostId = HOST_B)
        composeRule.waitForIdle()
        assertEquals("c2", shown.last())
    }

    @Test
    fun aTapWhileTheLastChatIsReadIsNotCoveredByIt() {
        val disk = CompletableDeferred<Unit>().also { slowDisk = it }
        start()
        taps.tap(ChatPlace(HOST_A, "c3"))
        composeRule.waitForIdle()
        assertEquals("c3", shown.last())
        disk.complete(Unit)
        composeRule.waitForIdle()
        assertEquals("c3", shown.last())
    }

    /** A copied Troupe folder gives two computers the same chats. */
    @Test
    fun theSameChatOnAnotherComputerIsAnotherChatOnScreen() {
        start()
        assertEquals(ChatPlace(HOST_A, "c1"), places.last())
        taps.tap(ChatPlace(HOST_B, "c1"))
        composeRule.waitForIdle()
        sessions.activeHostId.value = HOST_B
        sessions.workspace.value = FakeWorkspace(hostId = HOST_B)
        composeRule.waitForIdle()
        assertEquals(ChatPlace(HOST_B, "c1"), places.last())
    }

    @Test
    fun aTapForAComputerThatIsGoneStaysWhereItIs() {
        start()
        taps.tap(ChatPlace("host-gone", "c9"))
        composeRule.waitForIdle()
        assertEquals("c1", shown.last())
        assertNull(taps.pending.value)
    }
}
