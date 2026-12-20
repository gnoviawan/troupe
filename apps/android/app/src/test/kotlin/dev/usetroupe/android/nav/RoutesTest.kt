package dev.usetroupe.android.nav

import androidx.compose.runtime.mutableStateListOf
import dev.usetroupe.android.ui.Gate
import org.junit.Assert.assertEquals
import org.junit.Test

class RoutesTest {
    private val all = listOf(
        Route.Loading, Route.SignIn, Route.NoHosts, Route.Shell, Route.Chat("c1"), Route.Launcher("p1"), Route.Launcher(null),
        Route.AddHost, Route.ScanQr, Route.PairingCode, Route.Paired,
        Route.Subagent("c1", "termul-subagent:a|b"), Route.Diff("c1", "/src/a b|c.ts"), Route.Diff("c1", "/src/x.ts", "toolu_1"),
    )

    @Test
    fun everyRouteSurvivesTheSavedStateRoundTrip() {
        all.forEach { assertEquals(it, Route.decode(Route.encode(it))) }
    }

    @Test
    fun theGateReplacesTheRootAndKeepsWhatIsAboveTheSameRoot() {
        assertEquals(listOf(Route.Shell), BackStack.forGate(listOf(Route.Loading), Gate.Shell))
        val inChat = listOf(Route.Shell, Route.Chat("c1"))
        assertEquals(inChat, BackStack.forGate(inChat, Gate.Shell))
        assertEquals(listOf(Route.Loading), BackStack.forGate(emptyList(), Gate.Loading))
    }

    @Test
    fun aFirstComputerLandsOnTheConnectedScreenHoweverItWasAdded() {
        val viaCode = listOf(Route.SignIn, Route.PairingCode)
        val viaGitHub = listOf(Route.NoHosts)
        val expected = listOf(Route.Shell, Route.Paired)
        assertEquals(expected, BackStack.forGate(viaCode, Gate.Shell))
        assertEquals(expected, BackStack.forGate(viaGitHub, Gate.Shell))
        // The add flow's own "paired" step and the gate flip converge in either order.
        assertEquals(expected, BackStack.forGate(BackStack.paired(viaCode), Gate.Shell))
        assertEquals(expected, BackStack.paired(BackStack.forGate(viaCode, Gate.Shell)))
        assertEquals(expected, BackStack.paired(listOf(Route.Shell, Route.Chat("c1"), Route.AddHost, Route.ScanQr)))
        assertEquals(listOf(Route.Shell, Route.AddHost), BackStack.addAnother(expected))
    }

    @Test
    fun openingAChatReplacesTheChatOrLauncherOnTop() {
        assertEquals(listOf(Route.Shell, Route.Chat("c2")), BackStack.openChat(listOf(Route.Shell, Route.Chat("c1")), "c2"))
        assertEquals(
            listOf(Route.Shell, Route.Chat("c-new")),
            BackStack.openChat(listOf(Route.Shell, Route.Chat("c1"), Route.Launcher("p1")), "c-new"),
        )
        assertEquals(listOf(Route.Shell, Route.Chat("c1")), BackStack.openChat(listOf(Route.Shell), "c1"))
    }

    /** A rotation: the gate effect runs again over the restored stack and must keep it. */
    @Test
    fun replacingTheStackWithItselfKeepsIt() {
        val stack = mutableStateListOf(Route.Shell, Route.Chat("c1"), Route.Settings)
        BackStack.replace(stack, BackStack.forGate(stack, Gate.Shell))
        assertEquals(listOf(Route.Shell, Route.Chat("c1"), Route.Settings), stack.toList())
        BackStack.replace(stack, BackStack.push(stack, Route.Settings))
        assertEquals(listOf(Route.Shell, Route.Chat("c1"), Route.Settings), stack.toList())
        BackStack.replace(stack, BackStack.pop(stack))
        assertEquals(listOf(Route.Shell, Route.Chat("c1")), stack.toList())
    }

    @Test
    fun popNeverEmptiesTheStack() {
        assertEquals(listOf(Route.Shell), BackStack.pop(listOf(Route.Shell)))
        assertEquals(listOf(Route.Shell), BackStack.pop(listOf(Route.Shell, Route.Chat("c1"))))
        assertEquals(listOf(Route.Shell), BackStack.toRoot(listOf(Route.Shell, Route.Chat("c1"), Route.AddHost)))
        assertEquals(listOf(Route.Shell, Route.AddHost), BackStack.push(listOf(Route.Shell, Route.AddHost), Route.AddHost))
    }

    @Test
    fun aSubagentAndADiffSitOnTheirChatAndLeaveWithIt() {
        val sub = listOf(Route.Shell, Route.Chat("c1"), Route.Subagent("c1", "d1"), Route.Diff("c1", "/a.ts", "d1"))
        assertEquals(listOf(Route.Shell, Route.Chat("c2")), BackStack.openChat(sub, "c2"))
        assertEquals("c1", Route.Diff("c1", "/a.ts").chatOnScreen)
        assertEquals(listOf(Route.Shell, Route.Chat("c1"), Route.Subagent("c1", "d1")), BackStack.pop(sub))
    }

    @Test
    fun previousAndNextReplaceTheDiffSoBackLeavesTheDiff() {
        val chat = listOf(Route.Shell, Route.Chat("c1"))
        val first = BackStack.openDiff(chat, Route.Diff("c1", "/a.ts"))
        val second = BackStack.openDiff(first, Route.Diff("c1", "/b.ts"))
        assertEquals(chat + Route.Diff("c1", "/b.ts"), second)
        assertEquals(chat, BackStack.pop(second))
    }
}
