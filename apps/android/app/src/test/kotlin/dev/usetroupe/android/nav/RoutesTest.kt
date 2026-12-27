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
        Pin(Route.Loading, "loading", "Loading"),
        Pin(Route.SignIn, "sign-in", "SignIn"),
        Pin(Route.NoHosts, "no-hosts", "NoHosts"),
        Pin(Route.TabRoot(Tab.Chats), "tab:Chats", "TabRoot(tab=Chats)", covered = true),
        Pin(Route.TabRoot(Tab.Terminal), "tab:Terminal", "TabRoot(tab=Terminal)", covered = true),
        Pin(Route.TabRoot(Tab.Files), "tab:Files", "TabRoot(tab=Files)", covered = true),
        Pin(Route.TabRoot(Tab.GitHub), "tab:GitHub", "TabRoot(tab=GitHub)", covered = true),
        Pin(Route.Search, "search", "Search", covered = true),
        Pin(Route.Chat("c|1"), "chat:c|1", "Chat(chatId=c|1, screen=null)", covered = true, chat = "c|1"),
        Pin(Route.Chat("c1", screen = "new:t|1"), "chat-on:c1|new%3At%7C1", "new:t|1", covered = true, chat = "c1"),
        Pin(Route.Starting("new:t1", from = null), "starting:new%3At1|", "new:t1", covered = true, chat = "new:t1"),
        Pin(Route.Starting("new:t1", Route.Launcher("p|1")), "starting:new%3At1|launcher%3Ap%7C1", "new:t1", covered = true, chat = "new:t1"),
        Pin(Route.Starting("new:t1", Route.Launcher(null)), "starting:new%3At1|launcher%3A", "new:t1", covered = true, chat = "new:t1"),
        Pin(Route.Launcher("p1"), "launcher:p1", "Launcher(projectId=p1)", covered = true),
        Pin(Route.Launcher(null), "launcher:", "Launcher(projectId=null)", covered = true),
        Pin(Route.AddHost, "add-host", "AddHost"),
        Pin(Route.ScanQr, "scan-qr", "ScanQr"),
        Pin(Route.PairingCode, "pairing-code", "PairingCode"),
        Pin(Route.Paired, "paired", "Paired"),
        Pin(Route.Settings, "settings", "Settings"),
        Pin(Route.Computers, "computers", "Computers"),
        Pin(Route.Subagent("c1", "termul-subagent:a|b"), "subagent:c1|termul-subagent%3Aa%7Cb", "Subagent(chatId=c1, toolCallId=termul-subagent:a|b)", chat = "c1"),
        Pin(Route.Diff("c1", "/src/a b|c.ts"), "diff:c1|%2Fsrc%2Fa+b%7Cc.ts|", "Diff(chatId=c1, path=/src/a b|c.ts, subagentId=null)", chat = "c1"),
        Pin(Route.Diff("c1", "/x.ts", "toolu_1"), "diff:c1|%2Fx.ts|toolu_1", "Diff(chatId=c1, path=/x.ts, subagentId=toolu_1)", chat = "c1"),
        Pin(Route.TerminalSession("t:1"), "terminal:t:1", "TerminalSession(terminalId=t:1)"),
        Pin(Route.TerminalSnapshots, "terminal-snapshots", "TerminalSnapshots"),
        Pin(Route.FileView("/w/a|b c.md"), "file:%2Fw%2Fa%7Cb+c.md|", "FileView(path=/w/a|b c.md, line=null)", covered = true),
        Pin(Route.FileView("/w/x.kt", 12), "file:%2Fw%2Fx.kt|12", "FileView(path=/w/x.kt, line=12)", covered = true),
        Pin(Route.FileSearch, "file-search", "FileSearch", covered = true),
        Pin(Route.GitDiff("src/a b.ts", staged = true), "git-diff:src%2Fa+b.ts|true", "GitDiff(path=src/a b.ts, staged=true)", covered = true),
        Pin(Route.GitDiff("x|y.ts", staged = false), "git-diff:x%7Cy.ts|false", "GitDiff(path=x|y.ts, staged=false)", covered = true),
        Pin(Route.GitHistory, "git-history", "GitHistory", covered = true),
        Pin(Route.Commit("c0ffee"), "commit:c0ffee", "Commit(hash=c0ffee)", covered = true),
        Pin(Route.CommitDiff("c0ffee", "docs/a|b.md"), "commit-diff:c0ffee|docs%2Fa%7Cb.md", "CommitDiff(hash=c0ffee, path=docs/a|b.md)", covered = true),
        Pin(Route.GithubItem("pr", 128), "github-item:pr|128", "GithubItem(kind=pr, number=128)", covered = true),
        Pin(Route.GithubChecks(128), "github-checks:128", "GithubChecks(number=128)", covered = true),
    )

    /** [covered]: an unreachable computer's cover goes over it. [chat]: the chat it keeps open. */
    private class Pin(val route: Route, val saved: String, val screenKey: String, val covered: Boolean = false, val chat: String? = null)

    @Test
    fun aDiffsPreviousAndNextReplaceTheScreenOnTop() {
        val files = listOf(Route.TabRoot(Tab.Files), Route.GitDiff("a.ts", staged = false))
        assertEquals(listOf(Route.TabRoot(Tab.Files), Route.GitDiff("b.ts", staged = false)), BackStack.replaceTop(files, Route.GitDiff("b.ts", staged = false)))
    }

    @Test
    fun aScreenSavedByAnEarlierVersionStillOpens() {
        saved.forEach {
            assertEquals(it.route, Route.decode(it.saved))
            assertEquals(it.saved, Route.encode(it.route))
        }
    }

    @Test
    fun savedTextThatNamesNoScreenIsDropped() {
        listOf("", "nope", "nope:1", "settings:x", "search:", "chat", "chat:", "chat-on:c1", "launcher", "terminal:", "commit:", "tab:Nope", "diff:c1|a", "github-item:pr|x", "github-checks:")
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
        assertEquals(listOf(Home), BackStack.forGate(listOf(Route.SignIn, Route.AddHost), Gate.Shell))
        val inChat = listOf(Home, Route.Chat("c1"))
        assertEquals(inChat, BackStack.forGate(inChat, Gate.Shell))
        assertEquals(listOf(Route.Loading), BackStack.forGate(emptyList(), Gate.Loading))
    }

    @Test
    fun aFirstComputerLandsOnTheConnectedScreenHoweverItWasAdded() {
        val viaCode = listOf(Route.SignIn, Route.PairingCode)
        val viaGitHub = listOf(Route.NoHosts)
        assertTrue(BackStack.firstComputer(viaCode, Gate.Shell))
        assertTrue(BackStack.firstComputer(viaGitHub, Gate.Shell))
        // The add flow's own "paired" step before the gate flips keeps it a first computer.
        assertEquals(listOf(Route.SignIn, Route.Paired), BackStack.paired(viaCode))
        assertTrue(BackStack.firstComputer(BackStack.paired(viaCode), Gate.Shell))
        assertFalse(BackStack.firstComputer(listOf(Route.Loading), Gate.Shell))
        assertFalse(BackStack.firstComputer(viaCode, Gate.SignIn))
        // In the shell: Chats shows the connected screen and every other tab starts over.
        assertEquals(Tab.Chats, TabStacks.Paired.current)
        assertEquals(listOf(Home, Route.Paired), TabStacks.Paired.visible)
        Tab.entries.filter { it != Tab.Chats }.forEach { assertEquals(listOf(Route.TabRoot(it)), TabStacks.Paired.stacks.getValue(it)) }
        assertEquals(listOf(Home, Route.Paired), BackStack.paired(listOf(Home, Route.Chat("c1"), Route.AddHost, Route.ScanQr)))
        assertEquals(listOf(Home, Route.AddHost), BackStack.addAnother(listOf(Home, Route.Paired)))
    }

    @Test
    fun openingAChatReplacesTheChatOrLauncherOnTop() {
        assertEquals(listOf(Home, Route.Chat("c2")), BackStack.openChat(listOf(Home, Route.Chat("c1")), "c2"))
        assertEquals(
            listOf(Home, Route.Chat("c-new")),
            BackStack.openChat(listOf(Home, Route.Chat("c1"), Route.Launcher("p1")), "c-new"),
        )
        assertEquals(listOf(Home, Route.Chat("c1")), BackStack.openChat(listOf(Home), "c1"))
    }

    @Test
    fun aSentNewChatTakesTheLaunchersPlaceAndBecomesItsChatOnTheSameScreen() {
        val launcher = Route.Launcher("p1")
        val starting = BackStack.openStart(listOf(Home, launcher), "new:t1")
        assertEquals("Back goes Home, not to an empty composer", listOf(Home, Route.Starting("new:t1", launcher)), starting)
        assertEquals("nothing to settle yet", starting, BackStack.settleStarts(starting, mapOf("new:t1" to null)))

        val started = BackStack.settleStarts(starting, mapOf("new:t1" to "c-new"))
        assertEquals("c-new", started.last().chatOnScreen)
        assertEquals("the same screen", starting.last().screenKey, started.last().screenKey)
    }

    @Test
    fun aNewChatThatDidNotStartGivesWayToTheComposerItCameFrom() {
        val launcher = Route.Launcher("p1")
        assertEquals(listOf(Home, launcher), BackStack.settleStarts(BackStack.openStart(listOf(Home, launcher), "new:t1"), emptyMap()))
        assertEquals(listOf(Home), BackStack.settleStarts(BackStack.openStart(listOf(Home), "new:t1"), emptyMap()))
        val covered = BackStack.openStart(listOf(Home, launcher), "new:t1") + Route.Launcher("p2")
        assertEquals("what is open over it stays", listOf(Home, Route.Launcher("p2")), BackStack.settleStarts(covered, emptyMap()))
    }

    @Test
    fun aChatThatSwitchedAgentsStaysOnItsScreen() {
        val chat = Route.Chat("c1")
        val switched = BackStack.continueChat(listOf(Home, chat, Route.Diff("c1", "/a.ts")), "c2")
        assertEquals("c2", switched.last().chatOnScreen)
        assertEquals(listOf(Home.screenKey, chat.screenKey), switched.map { it.screenKey })
    }

    /** A rotation: the gate effect runs again over the restored stack and must keep it. */
    @Test
    fun replacingTheStackWithItselfKeepsIt() {
        val stack = mutableStateListOf(Home, Route.Chat("c1"), Route.Settings)
        BackStack.replace(stack, BackStack.forGate(stack, Gate.Shell))
        assertEquals(listOf(Home, Route.Chat("c1"), Route.Settings), stack.toList())
        BackStack.replace(stack, BackStack.push(stack, Route.Settings))
        assertEquals(listOf(Home, Route.Chat("c1"), Route.Settings), stack.toList())
        BackStack.replace(stack, BackStack.pop(stack))
        assertEquals(listOf(Home, Route.Chat("c1")), stack.toList())
    }

    @Test
    fun popNeverEmptiesTheStack() {
        assertEquals(listOf(Home), BackStack.pop(listOf(Home)))
        assertEquals(listOf(Home), BackStack.pop(listOf(Home, Route.Chat("c1"))))
        assertEquals(listOf(Home), BackStack.toRoot(listOf(Home, Route.Chat("c1"), Route.AddHost)))
        assertEquals(listOf(Home, Route.AddHost), BackStack.push(listOf(Home, Route.AddHost), Route.AddHost))
    }

    @Test
    fun aSubagentAndADiffSitOnTheirChatAndLeaveWithIt() {
        val sub = listOf(Home, Route.Chat("c1"), Route.Subagent("c1", "d1"), Route.Diff("c1", "/a.ts", "d1"))
        assertEquals(listOf(Home, Route.Chat("c2")), BackStack.openChat(sub, "c2"))
        assertEquals("c1", Route.Diff("c1", "/a.ts").chatOnScreen)
        assertEquals(listOf(Home, Route.Chat("c1"), Route.Subagent("c1", "d1")), BackStack.pop(sub))
    }

    @Test
    fun previousAndNextReplaceTheDiffSoBackLeavesTheDiff() {
        val chat = listOf(Home, Route.Chat("c1"))
        val first = BackStack.openDiff(chat, Route.Diff("c1", "/a.ts"))
        val second = BackStack.openDiff(first, Route.Diff("c1", "/b.ts"))
        assertEquals(chat + Route.Diff("c1", "/b.ts"), second)
        assertEquals(chat, BackStack.pop(second))
    }

    @Test
    fun eachTabKeepsItsOwnStackWhileAnotherShows() {
        val inChat = TabStacks.Initial.openChat("c1")
        val onFiles = inChat.select(Tab.Files).edit { BackStack.push(it, Route.Settings) }
        assertEquals(listOf(Route.TabRoot(Tab.Files), Route.Settings), onFiles.visible)
        val backOnChats = onFiles.select(Tab.Chats)
        assertEquals(listOf(Home, Route.Chat("c1")), backOnChats.visible)
        assertEquals("Files kept its place", listOf(Route.TabRoot(Tab.Files), Route.Settings), backOnChats.select(Tab.Files).visible)
    }

    @Test
    fun tappingTheTabOnScreenGoesBackToItsRoot() {
        val deep = TabStacks.Initial.openChat("c1").edit { BackStack.push(it, Route.Subagent("c1", "d1")) }
        assertEquals(listOf(Home), deep.select(Tab.Chats).visible)
        assertSame("a tab already at its root stays as it is", TabStacks.Initial, TabStacks.Initial.select(Tab.Chats))
    }

    @Test
    fun backPopsTheTabThenReturnsToChatsThenExits() {
        val onTerminal = TabStacks.Initial.openChat("c1").select(Tab.Terminal).edit { BackStack.push(it, Route.AddHost) }
        val popped = onTerminal.back()!!
        assertEquals(listOf(Route.TabRoot(Tab.Terminal)), popped.visible)
        val toChats = popped.back()!!
        assertEquals(Tab.Chats, toChats.current)
        assertEquals("Chats is where it was left", listOf(Home, Route.Chat("c1")), toChats.visible)
        val home = toChats.back()!!
        assertEquals(listOf(Home), home.visible)
        assertNull("back on Home leaves the app", home.back())
    }

    @Test
    fun openingAChatFromAnyTabShowsItOnChatsAboveSearch() {
        val searching = TabStacks.Initial.edit { BackStack.push(it, Route.Search) }.select(Tab.GitHub)
        val opened = searching.openChat("c2")
        assertEquals(Tab.Chats, opened.current)
        assertEquals("back from the chat returns to the results", listOf(Home, Route.Search, Route.Chat("c2")), opened.visible)
    }

    @Test
    fun theFourStacksSurviveTheSavedStateRoundTrip() {
        val nav = TabStacks.Initial.openChat("c|1").edit { BackStack.push(it, Route.Diff("c|1", "/a #b.ts")) }
            .select(Tab.Files).edit { BackStack.push(it, Route.Settings) }
        assertEquals(nav, TabStacks.decode(TabStacks.encode(nav)))
        assertEquals(TabStacks.Initial, TabStacks.decode(listOf("Nope")))
    }
}
