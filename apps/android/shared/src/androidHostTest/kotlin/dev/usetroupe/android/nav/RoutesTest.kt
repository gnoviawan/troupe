package dev.usetroupe.android.nav

import androidx.compose.runtime.mutableStateListOf
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private val Home = Route.TabRoot(Tab.Chats)

class RoutesTest {
    /** What each screen is saved as: a stack that an earlier version saved must still open. */
    private val saved = listOf(
        Pin(HostsRoute.Loading, "loading", "Loading"),
        Pin(HostsRoute.SignIn, "sign-in", "SignIn"),
        Pin(HostsRoute.NoHosts, "no-hosts", "NoHosts"),
        Pin(Route.TabRoot(Tab.Chats), "tab:Chats", "TabRoot(tab=Chats)", covered = true),
        Pin(Route.TabRoot(Tab.Terminal), "tab:Terminal", "TabRoot(tab=Terminal)", covered = true),
        Pin(Route.TabRoot(Tab.Files), "tab:Files", "TabRoot(tab=Files)", covered = true),
        Pin(Route.TabRoot(Tab.GitHub), "tab:GitHub", "TabRoot(tab=GitHub)", covered = true),
        Pin(ChatsRoute.Search, "search", "Search", covered = true),
        Pin(ChatsRoute.Chat("c|1"), "chat:c|1", "Chat(chatId=c|1, screen=null)", covered = true, chat = "c|1"),
        Pin(ChatsRoute.Chat("c1", screen = "new:t|1"), "chat-on:c1|new%3At%7C1", "new:t|1", covered = true, chat = "c1"),
        Pin(ChatsRoute.Starting("new:t1"), "starting:new:t1", "new:t1", covered = true, chat = "new:t1"),
        Pin(HostsRoute.AddHost, "add-host", "AddHost"),
        Pin(HostsRoute.ScanQr, "scan-qr", "ScanQr"),
        Pin(HostsRoute.PairingCode, "pairing-code", "PairingCode"),
        Pin(HostsRoute.Paired, "paired", "Paired"),
        Pin(SettingsRoute.Settings, "settings", "Settings"),
        Pin(SettingsRoute.Notifications, "notifications", "Notifications"),
        Pin(SettingsRoute.Account, "settings-account", "Account"),
        Pin(SettingsRoute.About, "settings-about", "About"),
        Pin(SettingsRoute.Skills, "settings-skills", "Skills"),
        Pin(SettingsRoute.Projects, "settings-projects", "Projects"),
        Pin(SettingsRoute.Project("p-web"), "settings-project:p-web", "Project(id=p-web)"),
        Pin(SettingsRoute.Agents, "settings-agents", "Agents"),
        Pin(SettingsRoute.Accounts, "settings-accounts", "Accounts"),
        Pin(SettingsRoute.Subagents, "settings-subagents", "Subagents"),
        Pin(SettingsRoute.Connectors, "settings-connectors", "Connectors"),
        Pin(SettingsRoute.Connector("a:1"), "settings-connector:a:1", "Connector(id=a:1)"),
        Pin(SettingsRoute.ConnectorAddress("a:1"), "settings-connector-address:a:1", "ConnectorAddress(id=a:1)"),
        Pin(SettingsRoute.ConnectorCatalog, "settings-connector-catalog", "ConnectorCatalog"),
        Pin(SettingsRoute.ConnectorLink, "settings-connector-link", "ConnectorLink"),
        Pin(HostsRoute.Computers, "computers", "Computers"),
        Pin(HostsRoute.Computer("h:1"), "computer:h:1", "Computer(hostId=h:1)"),
        Pin(HostsRoute.Devices, "devices", "Devices"),
        Pin(HostsRoute.AddDevice, "add-device", "AddDevice"),
        Pin(ChatsRoute.Subagent("c1", "termul-subagent:a|b"), "subagent:c1|termul-subagent%3Aa%7Cb", "Subagent(chatId=c1, toolCallId=termul-subagent:a|b)", chat = "c1"),
        Pin(ChatsRoute.Diff("c1", "/src/a b|c.ts"), "diff:c1|%2Fsrc%2Fa+b%7Cc.ts|", "Diff(chatId=c1, path=/src/a b|c.ts, subagentId=null)", chat = "c1"),
        Pin(ChatsRoute.Diff("c1", "/x.ts", "toolu_1"), "diff:c1|%2Fx.ts|toolu_1", "Diff(chatId=c1, path=/x.ts, subagentId=toolu_1)", chat = "c1"),
        Pin(TerminalRoute.TerminalSession("t:1"), "terminal:t:1", "TerminalSession(terminalId=t:1)"),
        Pin(TerminalRoute.TerminalSnapshots, "terminal-snapshots", "TerminalSnapshots"),
        Pin(FilesRoute.FileView("/w/a|b c.md"), "file:%2Fw%2Fa%7Cb+c.md|", "FileView(path=/w/a|b c.md, line=null)", covered = true),
        Pin(FilesRoute.FileView("/w/x.kt", 12), "file:%2Fw%2Fx.kt|12", "FileView(path=/w/x.kt, line=12)", covered = true),
        Pin(FilesRoute.FileSearch, "file-search", "FileSearch", covered = true),
        Pin(FilesRoute.GitDiff("src/a b.ts", staged = true), "git-diff:src%2Fa+b.ts|true", "GitDiff(path=src/a b.ts, staged=true)", covered = true),
        Pin(FilesRoute.GitDiff("x|y.ts", staged = false), "git-diff:x%7Cy.ts|false", "GitDiff(path=x|y.ts, staged=false)", covered = true),
        Pin(FilesRoute.GitHistory, "git-history", "GitHistory", covered = true),
        Pin(FilesRoute.Commit("c0ffee"), "commit:c0ffee", "Commit(hash=c0ffee)", covered = true),
        Pin(FilesRoute.CommitDiff("c0ffee", "docs/a|b.md"), "commit-diff:c0ffee|docs%2Fa%7Cb.md", "CommitDiff(hash=c0ffee, path=docs/a|b.md)", covered = true),
        Pin(GithubRoute.GithubItem("pr", 128), "github-item:pr|128", "GithubItem(kind=pr, number=128)", covered = true),
        Pin(GithubRoute.GithubChecks(128), "github-checks:128", "GithubChecks(number=128)", covered = true),
    )

    /** [covered]: an unreachable computer's cover goes over it. [chat]: the chat it keeps open. */
    private class Pin(val route: Route, val saved: String, val screenKey: String, val covered: Boolean = false, val chat: String? = null)

    @Test
    fun aDiffsPreviousAndNextReplaceTheScreenOnTop() {
        val files = listOf(Route.TabRoot(Tab.Files), FilesRoute.GitDiff("a.ts", staged = false))
        assertEquals(listOf(Route.TabRoot(Tab.Files), FilesRoute.GitDiff("b.ts", staged = false)), BackStack.replaceTop(files, FilesRoute.GitDiff("b.ts", staged = false)))
    }

    @Test
    fun aScreenSavedByAnEarlierVersionStillOpens() {
        saved.forEach {
            assertEquals(it.route, Route.decode(it.saved))
            assertEquals(it.saved, Route.encode(it.route))
        }
    }

    /** Without a form a screen would throw when Android saves the app. */
    @Test
    fun everyScreenHasASavedForm() {
        val screens = listOf(Route::class, HostsRoute::class, ChatsRoute::class, TerminalRoute::class, FilesRoute::class, GithubRoute::class, SettingsRoute::class)
            .flatMap { it.java.declaredClasses.toList() }
            .filter { Route::class.java.isAssignableFrom(it) && !it.isInterface }
        assertTrue(screens.size >= 25)
        assertEquals(emptyList<Class<*>>(), screens - Route.screens.map { it.type.java }.toSet())
        assertEquals("a screen without a line in the list above", emptySet<Class<*>>(), Route.screens.map { it.type.java }.toSet() - saved.map { it.route::class.java }.toSet())
        val names = Route.screens.map { it.name }
        assertEquals("one name, one screen", names.distinct(), names)
    }

    @Test
    fun theTabsAreSavedOneAfterTheOther() {
        val nav = TabStacks.Initial.openChat("c1").show(Tab.Files).edit { it + FilesRoute.FileSearch }.compose()
        val list = listOf("Chats", "#Chats", "tab:Chats", "#Terminal", "tab:Terminal", "#Files", "tab:Files", "file-search", "#GitHub", "tab:GitHub", "#<Files", "tab:Chats", "chat:c1")
        assertEquals(list, TabStacks.encode(nav))
        assertEquals(nav, TabStacks.decode(list))
    }

    @Test
    fun savedTextThatNamesNoScreenIsDropped() {
        listOf("", "nope", "nope:1", "settings:x", "search:", "chat", "chat:", "chat-on:c1", "starting:", "launcher:", "launcher:p1", "terminal:", "commit:", "tab:Nope", "diff:c1|a", "github-item:pr|x", "github-checks:")
            .forEach { assertNull(it, Route.decode(it)) }
    }

    @Test
    fun everyScreenKeepsItsKeyItsChatAndItsPlaceInTheShell() {
        saved.forEach {
            assertEquals(it.screenKey, it.route.screenKey)
            assertEquals(it.saved, it.chat, it.route.chatOnScreen)
            assertEquals(it.saved, it.covered, it.route.inWorkspace)
        }
    }

    @Test
    fun theGateReplacesTheRootAndKeepsWhatIsAboveTheSameRoot() {
        assertEquals(listOf(Home), BackStack.forGate(listOf(HostsRoute.SignIn, HostsRoute.AddHost), Gate.Shell))
        val inChat = listOf(Home, ChatsRoute.Chat("c1"))
        assertEquals(inChat, BackStack.forGate(inChat, Gate.Shell))
        assertEquals(listOf(HostsRoute.Loading), BackStack.forGate(emptyList(), Gate.Loading))
    }

    @Test
    fun aFirstComputerLandsOnTheConnectedScreenHoweverItWasAdded() {
        val viaCode = listOf(HostsRoute.SignIn, HostsRoute.PairingCode)
        val viaGitHub = listOf(HostsRoute.NoHosts)
        assertTrue(BackStack.firstComputer(viaCode, Gate.Shell))
        assertTrue(BackStack.firstComputer(viaGitHub, Gate.Shell))
        // The add flow's own "paired" step before the gate flips keeps it a first computer.
        assertEquals(listOf(HostsRoute.SignIn, HostsRoute.Paired), BackStack.paired(viaCode))
        assertTrue(BackStack.firstComputer(BackStack.paired(viaCode), Gate.Shell))
        assertFalse(BackStack.firstComputer(listOf(HostsRoute.Loading), Gate.Shell))
        assertFalse(BackStack.firstComputer(viaCode, Gate.SignIn))
        // In the shell: Chats shows the connected screen and every other tab starts over.
        assertEquals(Tab.Chats, TabStacks.Paired.current)
        assertEquals(listOf(Home, HostsRoute.Paired), TabStacks.Paired.visible)
        Tab.entries.filter { it != Tab.Chats }.forEach { assertEquals(listOf(Route.TabRoot(it)), TabStacks.Paired.stacks.getValue(it)) }
        assertEquals(listOf(Home, HostsRoute.Paired), BackStack.paired(listOf(Home, ChatsRoute.Chat("c1"), HostsRoute.AddHost, HostsRoute.ScanQr)))
        assertEquals(listOf(Home, HostsRoute.AddHost), BackStack.addAnother(listOf(Home, HostsRoute.Paired)))
    }

    @Test
    fun openingAChatReplacesTheChatOnTop() {
        assertEquals(listOf(Home, ChatsRoute.Chat("c2")), BackStack.openChat(listOf(Home, ChatsRoute.Chat("c1")), "c2"))
        assertEquals(listOf(Home, ChatsRoute.Chat("c1")), BackStack.openChat(listOf(Home), "c1"))
    }

    @Test
    fun aSentMessageShowsOverHomeAndBecomesItsChatOnTheSameScreen() {
        val starting = BackStack.openStart(listOf(Home), "new:t1")
        assertEquals("Back goes Home", listOf(Home, ChatsRoute.Starting("new:t1")), starting)
        assertEquals("nothing to settle yet", starting, BackStack.settleStarts(starting, mapOf("new:t1" to null)))

        val started = BackStack.settleStarts(starting, mapOf("new:t1" to "c-new"))
        assertEquals("c-new", started.last().chatOnScreen)
        assertEquals("the same screen", starting.last().screenKey, started.last().screenKey)
    }

    @Test
    fun aNewChatThatDidNotStartGivesWayToHome() {
        val starting = BackStack.openStart(listOf(Home), "new:t1")
        assertEquals(listOf(Home), BackStack.settleStarts(starting, emptyMap()))
        assertEquals("what is open over it stays", listOf(Home, SettingsRoute.Settings), BackStack.settleStarts(starting + SettingsRoute.Settings, emptyMap()))
    }

    @Test
    fun aChatThatSwitchedAgentsStaysOnItsScreen() {
        val chat = ChatsRoute.Chat("c1")
        val switched = BackStack.continueChat(listOf(Home, chat, ChatsRoute.Diff("c1", "/a.ts")), "c2")
        assertEquals("c2", switched.last().chatOnScreen)
        assertEquals(listOf(Home.screenKey, chat.screenKey), switched.map { it.screenKey })
    }

    /** A rotation: the gate effect runs again over the restored stack and must keep it. */
    @Test
    fun replacingTheStackWithItselfKeepsIt() {
        val stack = mutableStateListOf(Home, ChatsRoute.Chat("c1"), SettingsRoute.Settings)
        BackStack.replace(stack, BackStack.forGate(stack, Gate.Shell))
        assertEquals(listOf(Home, ChatsRoute.Chat("c1"), SettingsRoute.Settings), stack.toList())
        BackStack.replace(stack, BackStack.push(stack, SettingsRoute.Settings))
        assertEquals(listOf(Home, ChatsRoute.Chat("c1"), SettingsRoute.Settings), stack.toList())
        BackStack.replace(stack, BackStack.pop(stack))
        assertEquals(listOf(Home, ChatsRoute.Chat("c1")), stack.toList())
    }

    @Test
    fun popNeverEmptiesTheStack() {
        assertEquals(listOf(Home), BackStack.pop(listOf(Home)))
        assertEquals(listOf(Home), BackStack.pop(listOf(Home, ChatsRoute.Chat("c1"))))
        assertEquals(listOf(Home), BackStack.toRoot(listOf(Home, ChatsRoute.Chat("c1"), HostsRoute.AddHost)))
        assertEquals(listOf(Home, HostsRoute.AddHost), BackStack.push(listOf(Home, HostsRoute.AddHost), HostsRoute.AddHost))
    }

    @Test
    fun aSubagentAndADiffSitOnTheirChatAndLeaveWithIt() {
        val sub = listOf(Home, ChatsRoute.Chat("c1"), ChatsRoute.Subagent("c1", "d1"), ChatsRoute.Diff("c1", "/a.ts", "d1"))
        assertEquals(listOf(Home, ChatsRoute.Chat("c2")), BackStack.openChat(sub, "c2"))
        assertEquals("c1", ChatsRoute.Diff("c1", "/a.ts").chatOnScreen)
        assertEquals(listOf(Home, ChatsRoute.Chat("c1"), ChatsRoute.Subagent("c1", "d1")), BackStack.pop(sub))
    }

    @Test
    fun previousAndNextReplaceTheDiffSoBackLeavesTheDiff() {
        val chat = listOf(Home, ChatsRoute.Chat("c1"))
        val first = BackStack.openDiff(chat, ChatsRoute.Diff("c1", "/a.ts"))
        val second = BackStack.openDiff(first, ChatsRoute.Diff("c1", "/b.ts"))
        assertEquals(chat + ChatsRoute.Diff("c1", "/b.ts"), second)
        assertEquals(chat, BackStack.pop(second))
    }

    @Test
    fun eachTabKeepsItsOwnStackWhileAnotherShows() {
        val inChat = TabStacks.Initial.openChat("c1")
        val onFiles = inChat.select(Tab.Files).edit { BackStack.push(it, SettingsRoute.Settings) }
        assertEquals(listOf(Route.TabRoot(Tab.Files), SettingsRoute.Settings), onFiles.visible)
        val backOnChats = onFiles.select(Tab.Chats)
        assertEquals(listOf(Home, ChatsRoute.Chat("c1")), backOnChats.visible)
        assertEquals("Files kept its place", listOf(Route.TabRoot(Tab.Files), SettingsRoute.Settings), backOnChats.select(Tab.Files).visible)
    }

    @Test
    fun tappingTheTabOnScreenGoesBackToItsRoot() {
        val deep = TabStacks.Initial.openChat("c1").edit { BackStack.push(it, ChatsRoute.Subagent("c1", "d1")) }
        assertEquals(listOf(Home), deep.select(Tab.Chats).visible)
        assertSame("a tab already at its root stays as it is", TabStacks.Initial, TabStacks.Initial.select(Tab.Chats))
    }

    @Test
    fun backPopsTheTabThenReturnsToChatsThenExits() {
        val onTerminal = TabStacks.Initial.openChat("c1").select(Tab.Terminal).edit { BackStack.push(it, HostsRoute.AddHost) }
        val popped = onTerminal.back()!!
        assertEquals(listOf(Route.TabRoot(Tab.Terminal)), popped.visible)
        val toChats = popped.back()!!
        assertEquals(Tab.Chats, toChats.current)
        assertEquals("Chats is where it was left", listOf(Home, ChatsRoute.Chat("c1")), toChats.visible)
        val home = toChats.back()!!
        assertEquals(listOf(Home), home.visible)
        assertNull("back on Home leaves the app", home.back())
    }

    @Test
    fun aChatStartedFromAnotherTabGoesBackToThatTab() {
        val item = GithubRoute.GithubItem("pr", 128)
        val onItem = TabStacks.Initial.openChat("c1").select(Tab.GitHub).edit { BackStack.push(it, item) }
        val composing = onItem.compose()
        assertEquals("Home itself, not the chat that was open on it", listOf(Home), composing.visible)
        assertTrue(composing.rootGoesBack)
        assertEquals("asking again keeps the way back", composing, composing.compose())
        val back = composing.back()!!
        assertEquals(listOf(Route.TabRoot(Tab.GitHub), item), back.visible)
        assertNull("the way back is used once", back.returnTo)
    }

    @Test
    fun aComposerOpenedOverAChatGoesBackToWhatWasReadThere() {
        val chat = ChatsRoute.Chat("c1")
        for (open in listOf(listOf(chat), listOf(chat, FilesRoute.FileView("/w/a.kt", 3)))) {
            val composing = TabStacks.Initial.edit { it + open }.compose()
            assertEquals(listOf(Home), composing.visible)
            assertEquals("after the app was closed too", composing, TabStacks.decode(TabStacks.encode(composing)))
            val back = composing.back()!!
            assertEquals(listOf(Home) + open, back.visible)
            assertNull("the way back is used once", back.returnTo)
        }
    }

    @Test
    fun backToAnotherTabKeepsTheChatThatWasOpenBeside() {
        val inChat = TabStacks.Initial.openChat("c1")
        assertEquals(inChat.select(Tab.Files), inChat.select(Tab.Files).compose().back())
    }

    /** The way back was put aside while a chat in it moved on. */
    @Test
    fun aChatThatStartedOrClosedMeanwhileIsSoOnTheWayBack() {
        val composing = TabStacks.Initial.edit { BackStack.openStart(it, "new:t1") }.compose()
        val started = composing.edit(Tab.Chats) { BackStack.settleStarts(it, mapOf("new:t1" to "c9")) }
        assertEquals("c9", started.back()!!.visible.last().chatOnScreen)
        assertNull("nothing left to go back to", composing.edit(Tab.Chats, BackStack::toRoot).back())
    }

    @Test
    fun goingOnFromTheComposerForgetsTheTabItWasOpenedFrom() {
        assertFalse("Home's own composer has nowhere to go back to", TabStacks.Initial.compose().rootGoesBack)
        val composing = TabStacks.Initial.select(Tab.Files).compose()
        assertNull("the message was sent", composing.edit { BackStack.openStart(it, "new:t1") }.returnTo)
        assertNull("another chat was opened", composing.openChat("c1").returnTo)
        assertNull("another tab was tapped", composing.select(Tab.Terminal).returnTo)
        assertNull("Chats was tapped", composing.select(Tab.Chats).returnTo)
        assertEquals("another project keeps it", Tab.Files, composing.startProjectOver().returnTo?.tab)
    }

    @Test
    fun openingAChatFromAnyTabShowsItOnChatsAboveSearch() {
        val searching = TabStacks.Initial.edit { BackStack.push(it, ChatsRoute.Search) }.select(Tab.GitHub)
        val opened = searching.openChat("c2")
        assertEquals(Tab.Chats, opened.current)
        assertEquals("back from the chat returns to the results", listOf(Home, ChatsRoute.Search, ChatsRoute.Chat("c2")), opened.visible)
    }

    @Test
    fun theFourStacksSurviveTheSavedStateRoundTrip() {
        val nav = TabStacks.Initial.openChat("c|1").edit { BackStack.push(it, ChatsRoute.Diff("c|1", "/a #b.ts")) }
            .select(Tab.Files).edit { BackStack.push(it, SettingsRoute.Settings) }
        assertEquals(nav, TabStacks.decode(TabStacks.encode(nav)))
        assertEquals(TabStacks.Initial, TabStacks.decode(listOf("Nope")))
        val composing = nav.compose()
        assertEquals("with the tab that asked for the composer", composing, TabStacks.decode(TabStacks.encode(composing)))
    }
}
