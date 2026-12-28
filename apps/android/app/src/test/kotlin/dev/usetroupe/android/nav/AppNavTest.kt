package dev.usetroupe.android.nav

import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppNavTest {
    private val home = Route.TabRoot(Tab.Chats)
    private var gate = Gate.Loading
    private val nav = AppNav(mutableStateListOf(), mutableStateOf(TabStacks.Initial), mutableStateOf(false), mutableStateOf(null)) { gate }
    private val visible get() = nav.visible(gate)

    private suspend fun settle(next: Gate, lastChat: String? = null) {
        gate = next
        nav.follow(next) { lastChat }
    }

    @Test
    fun theFirstFrameIsBlankUntilTheGateSettles() = runTest {
        assertEquals(emptyList<Route>(), visible)
        settle(Gate.Loading)
        assertEquals(listOf(HostsRoute.Loading), visible)
    }

    @Test
    fun addingTheFirstComputerWalksFromSignInToTheConnectedScreen() = runTest {
        settle(Gate.SignIn)
        nav.push(HostsRoute.AddHost)
        nav.push(HostsRoute.PairingCode)
        assertEquals(listOf(HostsRoute.SignIn, HostsRoute.AddHost, HostsRoute.PairingCode), visible)
        nav.pop()
        assertEquals(listOf(HostsRoute.SignIn, HostsRoute.AddHost), visible)
        nav.showPaired()
        assertEquals(listOf(HostsRoute.SignIn, HostsRoute.Paired), visible)
        settle(Gate.Shell, lastChat = "c1")
        assertEquals("not the chat of another computer", listOf(home, HostsRoute.Paired), visible)
        nav.startOver()
        assertEquals(listOf(home), visible)
    }

    @Test
    fun aColdStartOpensTheLastChatOnce() = runTest {
        settle(Gate.Loading)
        settle(Gate.Shell, lastChat = "c1")
        assertEquals(listOf(home, ChatsRoute.Chat("c1")), visible)
        nav.toRoot()
        settle(Gate.Loading)
        settle(Gate.Shell, lastChat = "c1")
        assertEquals(listOf(home), visible)
    }

    @Test
    fun signingOutStartsTheNextSignInOnHome() = runTest {
        settle(Gate.Shell, lastChat = "c1")
        settle(Gate.SignIn)
        assertEquals(listOf(HostsRoute.SignIn), visible)
        settle(Gate.Shell)
        nav.startOver()
        assertEquals(TabStacks.Initial, nav.tabs)
    }

    @Test
    fun aScreenOpensOnItsTabWithOrWithoutShowingIt() = runTest {
        settle(Gate.Shell)
        nav.openOn(Tab.Files, FilesRoute.FileSearch)
        assertEquals(listOf(Route.TabRoot(Tab.Files), FilesRoute.FileSearch), visible)
        nav.pushOn(Tab.Chats, ChatsRoute.Search)
        assertEquals("the reader stays on Files", Tab.Files, nav.tabs.current)
        nav.showTab(Tab.Chats)
        assertEquals(listOf(home, ChatsRoute.Search), visible)
        nav.selectTab(Tab.Chats)
        assertEquals("a tap on the tab on screen", listOf(home), visible)
        nav.showTab(Tab.Files)
        assertEquals(listOf(Route.TabRoot(Tab.Files), FilesRoute.FileSearch), visible)
    }

    @Test
    fun anotherProjectStartsItsTabsOverAndLeavesTheChats() = runTest {
        settle(Gate.Shell)
        nav.startProject("host-a/p-web")
        nav.openChat("c1")
        nav.pushOn(Tab.Files, FilesRoute.FileSearch)
        nav.pushOn(Tab.Terminal, TerminalRoute.TerminalSnapshots)
        nav.openOn(Tab.GitHub, GithubRoute.GithubItem("issue", 12))
        val open = nav.tabs
        nav.startProject(null)
        nav.startProject("host-a/p-web")
        assertEquals("the same project, and a link that is away", open, nav.tabs)
        nav.startProject("host-a/p-api")
        assertEquals(TabStacks.Initial.openChat("c1").copy(current = Tab.GitHub), nav.tabs)
    }

    @Test
    fun theComposerIsAskedForOnceAndBackReturnsToTheTabThatAsked() = runTest {
        settle(Gate.Shell)
        nav.openOn(Tab.Files, FilesRoute.FileSearch)
        nav.openComposer()
        assertEquals(listOf(home), visible)
        assertTrue(nav.composerAsked)
        nav.composerOpened()
        assertFalse(nav.composerAsked)
        assertTrue(nav.back(gate))
        assertEquals(listOf(Route.TabRoot(Tab.Files), FilesRoute.FileSearch), visible)
    }

    @Test
    fun backSaysWhenThereIsNothingLeft() = runTest {
        settle(Gate.SignIn)
        nav.push(HostsRoute.AddHost)
        assertTrue(nav.back(gate))
        assertFalse(nav.back(gate))
        settle(Gate.Shell)
        nav.startOver()
        nav.openOn(Tab.GitHub, GithubRoute.GithubChecks(1))
        assertTrue(nav.back(gate))
        assertTrue(nav.back(gate))
        assertEquals(listOf(home), visible)
        assertFalse(nav.back(gate))
    }
}
