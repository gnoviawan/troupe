package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.feature.projects.terminal.TerminalListPhase
import dev.usetroupe.android.feature.projects.terminal.TerminalStatusUi
import dev.usetroupe.android.terminal.HistoryEntry
import dev.usetroupe.android.terminal.NotesCodec
import dev.usetroupe.android.terminal.ProjectNotes
import dev.usetroupe.android.terminal.SavedTerminal
import dev.usetroupe.android.terminal.Snapshot
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TerminalMappingTest {
    private val utc = ZoneOffset.UTC

    /** 2026-12-20 12:00 UTC. */
    private val now = 1_797_768_000_000L

    private fun entry(id: String, attached: Boolean = false) = TerminalSetEntry(id, "p", "/work/alpha-app", attached)

    @Test
    fun statusFollowsTheSessionAndTheHostsEntry() {
        assertEquals(TerminalStatusUi.NotOpen(elsewhere = false), TerminalMapping.status(null, entry("a")))
        assertEquals(TerminalStatusUi.NotOpen(elsewhere = true), TerminalMapping.status(null, entry("a", attached = true)))
        assertEquals(TerminalStatusUi.Connecting, TerminalMapping.status(TerminalStatus.Connecting, null))
        assertEquals(TerminalStatusUi.Live, TerminalMapping.status(TerminalStatus.Live, entry("a", attached = true)))
        assertEquals(TerminalStatusUi.Exited(1, null), TerminalMapping.status(TerminalStatus.Exited(1, null), null))
        assertEquals(
            TerminalStatusUi.Ended("claim revoked"),
            TerminalMapping.status(TerminalStatus.Lost("UNAUTHORIZED", "claim revoked"), null),
        )
        assertEquals(
            "the computer still lists it, so its shell may run",
            TerminalStatusUi.NotOpen(elsewhere = false),
            TerminalMapping.status(TerminalStatus.Lost("UNAUTHORIZED", "claim revoked"), entry("a")),
        )
    }

    @Test
    fun rowsKeepTheHostsOrderThenTerminalsOnlyThisPhoneHolds() {
        val facts = TerminalMapping.facts(
            listOf(entry("t-1"), entry("t-2", attached = true)),
            mapOf(
                "t-2" to TerminalMapping.glance(screen("t-2", listOf("$ ls", "README.md"), lastOutputAtMs = now - 4 * 60_000)),
                "t-9" to TerminalMapping.glance(screen("t-9", listOf("done"), status = TerminalStatus.Exited(0, null), cwd = "/work/alpha-app/db")),
            ),
        )
        val rows = rows(facts, mapOf("t-2" to "dev server"))

        assertEquals(listOf("t-1", "t-2", "t-9"), rows.map { it.id })
        assertEquals(listOf("Terminal 1", "dev server", "Terminal 3"), rows.map { it.name })
        assertEquals(listOf(null, "README.md", "done"), rows.map { it.lastLine })
        assertEquals("the project's own folder is said only when there is nothing else", listOf("alpha-app", null, "db"), rows.map { it.folder })
        assertEquals(listOf(null, "4m", null), rows.map { it.time })
        assertEquals(TerminalStatusUi.Exited(0, null), rows[2].status)
    }

    private fun rows(facts: List<TerminalFacts>, names: Map<String, String> = emptyMap()) =
        TerminalMapping.rows(facts, names, "/work/alpha-app/", now, utc, Locale.UK)

    @Test
    fun aProgramCannotDrawOutsideItsLine() {
        val rows = rows(
            TerminalMapping.facts(
                emptyList(),
                mapOf("t-1" to TerminalMapping.glance(screen("t-1", listOf("ok\u202Efdp.exe\u0007", "\uE0B0")))),
            ),
            mapOf("t-1" to "dev\nserver\u2066"),
        )
        assertEquals("dev server", rows.single().name)
        assertEquals("a line with private symbols only is no line", "okfdp.exe", rows.single().lastLine)
    }

    @Test
    fun awayTheListKeepsWhatWasReadAndWithoutAnythingReadItSaysSo() {
        val read = listOf(entry("a"))
        assertEquals(TerminalListPhase.Ready, TerminalMapping.phase(true, true, TerminalLinkState.Connecting, read, "Studio", away = true))
        assertEquals(
            TerminalListPhase.Unavailable("Terminals show here once Studio is connected."),
            TerminalMapping.phase(true, true, TerminalLinkState.Connecting, null, "Studio", away = true),
        )
    }

    @Test
    fun outputCannotCloseTheFenceOfItsMessage() {
        assertEquals("```\nplain\n```\n", TerminalMapping.chatDraft(listOf("plain")))
        assertEquals("`````\na\n````\nb\n`````\n", TerminalMapping.chatDraft(listOf("a", "````", "b")))
    }

    @Test
    fun savedScreensWithoutANameGetTheDate() {
        assertEquals("20 Dec, 12:00", TerminalMapping.savedName(now, utc, Locale.UK))
    }

    @Test
    fun phaseSaysWhyNothingIsListed() {
        assertEquals(TerminalListPhase.NoProject, TerminalMapping.phase(false, true, null, null, "Studio"))
        assertEquals(
            TerminalListPhase.Unavailable("Terminals show here once Studio is connected."),
            TerminalMapping.phase(true, false, null, null, "Studio"),
        )
        assertEquals(
            TerminalListPhase.Unavailable("This phone cannot reach the terminals on Studio."),
            TerminalMapping.phase(true, true, TerminalLinkState.Unavailable(RefusalReason.Revoked("AUTH_REVOKED")), emptyList(), "Studio"),
        )
        assertEquals(TerminalListPhase.Loading, TerminalMapping.phase(true, true, TerminalLinkState.Connecting, null, "Studio"))
        assertEquals(TerminalListPhase.Ready, TerminalMapping.phase(true, true, TerminalLinkState.Connecting, emptyList(), "Studio"))
    }

    @Test
    fun theHeaderNamesTheShellAndTheFolder() {
        assertEquals("zsh · alpha-app", TerminalMapping.detail(screen("a"), null))
        assertEquals("alpha-app", TerminalMapping.detail(screen("a", shell = null), null))
    }

    @Test
    fun anErrorExitShowsTheLastErrorLine() {
        val failed = screen(
            "a",
            listOf("applying 0008", "error: relation exists", "done"),
            status = TerminalStatus.Exited(1, null),
        )
        val exited = TerminalMapping.exited(failed, now - 3 * 60_000, now, utc, Locale.UK)!!
        assertEquals(1, exited.code)
        assertEquals("relation exists", exited.lastError)
        assertEquals("11:57, 3m ago", exited.whenLabel)

        val clean = TerminalMapping.exited(screen("a", listOf("error: old"), status = TerminalStatus.Exited(0, null)), null, now, utc, Locale.UK)!!
        assertNull(clean.lastError)
        assertNull(clean.whenLabel)
        assertNull(TerminalMapping.exited(screen("a"), null, now, utc, Locale.UK))
    }

    @Test
    fun timesReadAsTheMockupWritesThem() {
        assertEquals("Just now", TerminalMapping.ago(now - 10_000, now))
        assertEquals("5m ago", TerminalMapping.ago(now - 5 * 60_000, now))
        assertEquals("2h ago", TerminalMapping.ago(now - 2 * 3_600_000, now))
        assertEquals("3d ago", TerminalMapping.ago(now - 3 * 86_400_000L, now))
        assertEquals("Today 09:12", TerminalMapping.snapshotWhen(now - (2 * 60 + 48) * 60_000L, now, utc, Locale.UK))
        assertEquals("Yesterday 18:40", TerminalMapping.snapshotWhen(now - (17 * 60 + 20) * 60_000L, now, utc, Locale.UK))
        assertEquals("12 Dec", TerminalMapping.snapshotWhen(now - 8 * 86_400_000L, now, utc, Locale.UK))
    }

    @Test
    fun scrolledBackTheWindowEndsWithTheTopOfTheScreen() {
        val live = screen("a", listOf("s1", "s2", "s3", "s4"))
        assertEquals(live.lines, TerminalMapping.window(emptyList(), live, 0))
        val window = TerminalMapping.window(listOf(line("h9"), line("h10")), live, 2)
        assertEquals(listOf("h9", "h10", "s1", "s2"), window.map { it.text })
    }

    @Test
    fun recentChipsAreDistinctNewestFirst() {
        val history = listOf("bun test", "ls", "bun test", "git status", "make", "pwd").map { HistoryEntry(it, "Terminal 1", now) }
        assertEquals(listOf("bun test", "ls", "git status", "make"), TerminalMapping.recent(history))
    }

    @Test
    fun aPlainlyTypedLineIsACommand() {
        val tracker = LineTracker()
        assertEquals(emptyList<String>(), tracker.input("echo helo"))
        tracker.key(TerminalKey.Backspace)
        assertEquals(listOf("echo hel"), tracker.input("\r"))
        tracker.input("ech")
        assertEquals("echo", tracker.input("o\r").single())
    }

    @Test
    fun anEditTheShellCouldHaveChangedDropsTheLine() {
        val tracker = LineTracker()
        tracker.input("git st")
        tracker.key(TerminalKey.Tab)
        assertNull(tracker.key(TerminalKey.Enter))
        tracker.key(TerminalKey.Up)
        assertNull(tracker.key(TerminalKey.Enter))
        // Ctrl+C starts a clean line again.
        tracker.input("sleep 9")
        tracker.control('c')
        assertEquals(listOf("ls"), tracker.input("ls\n"))
    }

    @Test
    fun notesSurviveTheRoundTripAndBadJsonReadsEmpty() {
        val notes = ProjectNotes(
            names = mapOf("t-1" to "dev server"),
            history = listOf(HistoryEntry("bun run dev", "dev server", 5L)),
            snapshots = listOf(Snapshot("s", "Before", 7L, listOf(SavedTerminal("dev server", "/w", listOf("a", "b"))))),
        )
        assertEquals(notes, NotesCodec.decode(NotesCodec.encode(notes)))
        assertEquals(ProjectNotes(), NotesCodec.decode("{not json"))
    }
}
