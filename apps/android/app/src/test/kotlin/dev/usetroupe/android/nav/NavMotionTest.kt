package dev.usetroupe.android.nav

import androidx.navigationevent.NavigationEvent
import dev.usetroupe.android.feature.projects.shell.Tab
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class NavMotionTest {
    private val home = Route.TabRoot(Tab.Chats)
    private val chat = Route.Chat("c1")
    private val launcher = Route.Launcher("p1")
    private val diff = Route.Diff("c1", "a.ts")

    private fun assertMove(expected: NavMove, from: List<Route>, to: List<Route>) =
        assertEquals("$from -> $to", expected, navMove(from, to))

    @Test
    fun aDetailPushesAndBackReversesIt() {
        val details = listOf(
            chat, Route.Subagent("c1", "t"), diff, Route.FileView("a.md"), Route.TerminalSession("t1"), Route.TerminalSnapshots,
            Route.Settings, Route.Computers, Route.Notifications, Route.GithubItem("pr", 1), Route.GithubChecks(1), Route.GitHistory, Route.Commit("c0ffee"),
            Route.CommitDiff("c0ffee", "a.ts"), Route.AddHost, Route.ScanQr, Route.PairingCode, Route.Paired,
        )
        details.forEach {
            assertMove(NavMove.Push, listOf(home), listOf(home, it))
            assertMove(NavMove.Pop, listOf(home, it), listOf(home))
        }
        assertMove(NavMove.Pop, listOf(home, chat, diff), listOf(home))
    }

    @Test
    fun tabsSwitchAtOnceWhateverIsOpenOnThem() {
        val files = listOf(Route.TabRoot(Tab.Files), Route.FileView("a.md"))
        assertMove(NavMove.Instant, listOf(home, chat), files)
        assertMove(NavMove.Instant, files, listOf(home))
    }

    @Test
    fun newChatRisesAndGoesBackDown() {
        assertMove(NavMove.TaskUp, listOf(home), listOf(home, launcher))
        assertMove(NavMove.TaskUp, listOf(home, chat), listOf(home, chat, launcher))
        assertMove(NavMove.TaskDown, listOf(home, chat, launcher), listOf(home, chat))
        // Handing a pull request to an agent opens New chat on the Chats tab.
        assertMove(NavMove.TaskUp, listOf(Route.TabRoot(Tab.GitHub), Route.GithubItem("pr", 1)), listOf(home, launcher))
        assertMove(NavMove.Pop, listOf(home, launcher, Route.Settings), listOf(home, launcher))
    }

    @Test
    fun aSentNewChatBecomesItsChatInPlace() {
        val starting = BackStack.openStart(listOf(home, launcher), "new:t1")
        assertMove(NavMove.Instant, listOf(home, launcher), starting)
        assertMove(NavMove.Instant, starting, BackStack.settleStarts(starting, mapOf("new:t1" to "c9")))
        assertMove(NavMove.Instant, starting, BackStack.settleStarts(starting, emptyMap()))
        assertMove(NavMove.TaskUp, starting, starting + launcher)
        assertMove(NavMove.Push, listOf(home), BackStack.openStart(listOf(home), "new:t1"))
        assertMove(NavMove.Instant, listOf(home, chat, launcher), BackStack.openChat(listOf(home, chat, launcher), "c9"))
    }

    @Test
    fun aScreenThatSwapsItsSubjectDoesNotMove() {
        assertMove(NavMove.Instant, listOf(home, chat, diff), listOf(home, chat, diff.copy(path = "b.ts")))
        assertMove(NavMove.Instant, listOf(home, chat), listOf(home, Route.Chat("c2")))
        assertMove(NavMove.Instant, listOf(home, chat), listOf(home, chat))
    }

    @Test
    fun searchBootAndTheGateSwitchAtOnce() {
        assertMove(NavMove.Instant, listOf(home), listOf(home, Route.Search))
        assertMove(NavMove.Instant, listOf(home, Route.Search), listOf(home))
        assertMove(NavMove.Instant, listOf(Route.TabRoot(Tab.Files)), listOf(Route.TabRoot(Tab.Files), Route.FileSearch))
        assertMove(NavMove.Push, listOf(home, Route.Search), listOf(home, Route.Search, chat))
        assertMove(NavMove.Instant, listOf(Route.Loading), listOf(home))
        assertMove(NavMove.Instant, listOf(Route.SignIn), listOf(home, Route.Paired))
        assertMove(NavMove.Instant, listOf(home, Route.Settings), listOf(Route.SignIn))
    }

    @Test
    fun aFlowThatMovesOnReplacesWithAPush() {
        assertMove(NavMove.Push, listOf(home, Route.AddHost, Route.ScanQr), listOf(home, Route.Paired))
        assertMove(NavMove.Push, listOf(home, Route.Paired), listOf(home, Route.AddHost))
    }

    @Test
    fun pagesComeFromTheReadingEndAndASwipeCarriesThemItsOwnWay() {
        assertEquals(1, pageSide(rtl = false))
        assertEquals(-1, pageSide(rtl = true))
        for (rtl in listOf(false, true)) {
            assertEquals(1, pageSide(rtl, NavigationEvent.EDGE_LEFT))
            assertEquals(-1, pageSide(rtl, NavigationEvent.EDGE_RIGHT))
        }
    }

    @Test
    fun aSwipeTracksTheFingerThenEasesOutFromWhereItWasLetGo() {
        val easing = SwipeEasing()
        easing.track()
        listOf(0f, 0.1f, 0.25f, 0.4f).forEach { assertEquals(it, easing.transform(it), 0f) }

        easing.release()

        assertEquals("no jump at the release", 0.4f, easing.transform(0.4f), 1e-4f)
        assertEquals(1f, easing.transform(1f), 1e-4f)
        var last = 0.4f
        for (step in 41..100) {
            val now = easing.transform(step / 100f)
            assertTrue("keeps going forward at $step", now >= last)
            last = now
        }
        assertTrue("ahead of a constant speed", easing.transform(0.6f) > 0.6f)

        easing.track()
        assertEquals("the next swipe starts over", 0.5f, easing.transform(0.5f), 0f)
    }

    @Test
    fun aButtonThatGoesThroughTheSwipePathPlaysTheWholeCurve() {
        val easing = SwipeEasing()
        easing.track()
        easing.transform(0f)
        easing.release()
        assertTrue(easing.transform(0.3f) > 0.6f)
    }
}
