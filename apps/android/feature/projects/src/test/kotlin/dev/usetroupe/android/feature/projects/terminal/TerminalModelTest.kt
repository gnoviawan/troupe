package dev.usetroupe.android.feature.projects.terminal

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Status words, scroll gestures and the small copy rules the terminal screens follow. */
class TerminalModelTest {
    private fun tracker(scrolledBack: Int, scrollback: Int) = ScrollTracker().apply { sync(scrolledBack, scrollback) }

    private fun ScrollTracker.drag(delta: Float, sent: MutableList<Int>): Float = consume(delta, 10f) { sent += it }

    @Test
    fun dragPixelsBecomeWholeLines() {
        val sent = mutableListOf<Int>()
        val t = tracker(0, 100)
        assertEquals(25f, t.drag(25f, sent))
        assertEquals(listOf(2), sent)
        t.drag(5f, sent)
        assertEquals("the remainder carries over", listOf(2, 1), sent)
    }

    @Test
    fun theLiveScreenIsTheForwardEnd() {
        val sent = mutableListOf<Int>()
        assertEquals("nothing to come back to", 0f, tracker(0, 100).drag(-30f, sent))
        assertEquals(emptyList<Int>(), sent)
    }

    @Test
    fun theOldestLineIsTheBackEnd() {
        val sent = mutableListOf<Int>()
        val t = tracker(98, 100)
        assertEquals("only what reached the end is used, so a fling stops", 20f, t.drag(50f, sent))
        assertEquals(listOf(2), sent)
        assertEquals(0f, t.drag(10f, sent))
        assertEquals(listOf(2), sent)
    }

    @Test
    fun comingBackStopsAtTheLiveScreen() {
        val sent = mutableListOf<Int>()
        assertEquals(-35f, tracker(3, 100).drag(-45f, sent))
        assertEquals(listOf(-3), sent)
    }

    @Test
    fun exitWordsSayFailureOnlyForANonZeroCode() {
        assertEquals("Exited", exitedWord(0))
        assertEquals("Exited", exitedWord(null))
        assertEquals("Exited · code 1", exitedWord(1))
        assertEquals(StatusTone.Destructive, TerminalStatusUi.Exited(code = 2, signal = null).label()?.tone)
        assertEquals(StatusTone.Muted, TerminalStatusUi.Exited(code = 0, signal = null).label()?.tone)
    }

    @Test
    fun statusWords() {
        assertEquals(StatusLabel("Connecting", StatusTone.Muted, spinner = true), TerminalStatusUi.Connecting.label())
        assertEquals(StatusLabel("Live", StatusTone.Live), TerminalStatusUi.Live.label())
        assertEquals("Open on another device", TerminalStatusUi.NotOpen(elsewhere = true).label()?.word)
        assertNull("not open here and nowhere else: nothing honest to say", TerminalStatusUi.NotOpen(elsewhere = false).label())
        assertEquals(StatusLabel("Ended", StatusTone.Destructive), TerminalStatusUi.Ended("gone").label())
    }

    @Test
    fun restoreWarningNamesRunningTerminals() {
        assertEquals("dev server", joinNames(listOf("dev server")))
        assertEquals("dev server and tests", joinNames(listOf("dev server", "tests")))
        assertEquals("a, b and c", joinNames(listOf("a", "b", "c")))
        assertEquals("1 terminal", terminalCount(1))
        assertEquals("3 terminals", terminalCount(3))
    }
}
