package dev.usetroupe.android.feature.chat.transcript

import dev.usetroupe.android.feature.chat.transcript.markdown.MdBlockquote
import dev.usetroupe.android.feature.chat.transcript.markdown.MdCodeBlock
import dev.usetroupe.android.feature.chat.transcript.markdown.MdHeading
import dev.usetroupe.android.feature.chat.transcript.markdown.MdParagraph
import dev.usetroupe.android.feature.chat.transcript.markdown.MdText
import dev.usetroupe.android.feature.chat.transcript.markdown.TableLayout
import dev.usetroupe.android.feature.chat.transcript.markdown.WordFade
import dev.usetroupe.android.feature.chat.transcript.markdown.blockGap
import dev.usetroupe.android.feature.chat.transcript.markdown.codeFileName
import dev.usetroupe.android.feature.chat.transcript.markdown.codeLanguageLabel
import dev.usetroupe.android.feature.chat.transcript.markdown.shouldHighlight
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TranscriptLogicTest {
    private val history = OlderHistory(phase = OlderHistoryPhase.Idle, atHead = false)

    @Test
    fun jumpShowsOnlyWhenUnpinnedAndPastThreshold() {
        assertFalse(TranscriptFollow.showJump(pinned = true, distancePx = 500, thresholdPx = 144))
        assertFalse(TranscriptFollow.showJump(pinned = false, distancePx = 144, thresholdPx = 144))
        assertTrue(TranscriptFollow.showJump(pinned = false, distancePx = 145, thresholdPx = 144))
    }

    @Test
    fun aPrependThatKeepsTheFirstVisibleKeyIsLeftToTheList() {
        val old = listOf("turn:t2", "activity:turn:t2", "snapshot:agent:55")
        val new = listOf("user:seq-3", "activity:user:seq-3", "snapshot:agent:4") + old
        assertNull(TranscriptFollow.anchorAfterRekey(old, new, firstVisible = 0))
    }

    @Test
    fun aRekeyedLeadingWorkRowKeepsTheReadersPlace() {
        // The tail starts mid-turn: its work row is keyed by the turn's first item until the page
        // above brings the turn's user message.
        val old = listOf("activity:snapshot:agent:50", "snapshot:agent:55", "turn:t2", "activity:turn:t2")
        val new = listOf("user:seq-3", "activity:user:seq-3", "snapshot:agent:55", "turn:t2", "activity:turn:t2")
        // The re-keyed row sits right above the reply that survived, as it did before.
        assertEquals(1, TranscriptFollow.anchorAfterRekey(old, new, firstVisible = 0))
        assertNull(TranscriptFollow.anchorAfterRekey(old, new, firstVisible = 2))
        assertNull(TranscriptFollow.anchorAfterRekey(old, listOf("x", "y"), firstVisible = 0))
        assertNull(TranscriptFollow.anchorAfterRekey(emptyList(), new, firstVisible = 0))
    }

    @Test
    fun repinsOnlyWhenScrollingTowardNewerWithinThreshold() {
        assertTrue(TranscriptFollow.repins(towardNewer = true, distancePx = 40, thresholdPx = 144))
        assertFalse(TranscriptFollow.repins(towardNewer = false, distancePx = 0, thresholdPx = 144))
        assertFalse(TranscriptFollow.repins(towardNewer = true, distancePx = 200, thresholdPx = 144))
    }

    @Test
    fun unreadCountsRowsSinceUnpinnedAndCapsTheBadge() {
        assertEquals(3, TranscriptFollow.unread(rowCount = 13, rowCountWhenUnpinned = 10))
        assertEquals(0, TranscriptFollow.unread(rowCount = 8, rowCountWhenUnpinned = 10))
        assertEquals("99+", TranscriptFollow.badge(100))
        assertEquals("99", TranscriptFollow.badge(99))
        assertEquals("Scroll to latest", TranscriptFollow.jumpLabel(0))
        assertEquals("Scroll to latest (4 new)", TranscriptFollow.jumpLabel(4))
    }

    @Test
    fun loadsOlderOnlyAtTheTopWhileReading() {
        assertTrue(TranscriptFollow.shouldLoadOlder(0, scrollable = true, pinned = false, history = history))
        assertTrue(TranscriptFollow.shouldLoadOlder(-1, scrollable = true, pinned = false, history = history))
        assertFalse(TranscriptFollow.shouldLoadOlder(1, scrollable = true, pinned = false, history = history))
        assertFalse(TranscriptFollow.shouldLoadOlder(0, scrollable = false, pinned = false, history = history))
        assertFalse(TranscriptFollow.shouldLoadOlder(0, scrollable = true, pinned = true, history = history))
        assertFalse(TranscriptFollow.shouldLoadOlder(0, scrollable = true, pinned = false, history = history.copy(atHead = true)))
        assertFalse(
            TranscriptFollow.shouldLoadOlder(0, scrollable = true, pinned = false, history = history.copy(phase = OlderHistoryPhase.Loading)),
        )
    }

    @Test
    fun theFirstRowSaysWhereOlderHistoryStands() {
        fun row(history: OlderHistory, fits: Boolean = false, atLiveEdge: Boolean = false, outgrown: Boolean = true) =
            TranscriptFollow.olderRow(history, fits, atLiveEdge, outgrown)
        assertEquals(OlderRow.Loading, row(history.copy(phase = OlderHistoryPhase.Loading), atLiveEdge = true))
        assertEquals(OlderRow.Error, row(history.copy(phase = OlderHistoryPhase.Error), atLiveEdge = true))
        assertEquals(OlderRow.StartOfChat, row(history.copy(atHead = true)))
        assertEquals(OlderRow.StartOfChat, row(history.copy(atHead = true), atLiveEdge = true))
        assertNull(row(history.copy(atHead = true), fits = true, atLiveEdge = true, outgrown = false))
        // Scrolling there loads the page; where it can't, the row offers it.
        assertEquals(OlderRow.Loading, row(history))
        assertEquals(OlderRow.LoadMore, row(history, atLiveEdge = true))
        assertEquals(OlderRow.LoadMore, row(history, fits = true))
    }

    @Test
    fun aPageLandsAboveTheFirstRow() {
        val old = listOf("activity:snapshot:agent:50", "snapshot:agent:55", "turn:t2")
        assertEquals(2, TranscriptFollow.landedBelow(old, listOf("user:seq-1", "activity:user:seq-1") + old))
        assertEquals(1, TranscriptFollow.landedBelow(old, listOf("user:seq-3", "activity:user:seq-3", "snapshot:agent:55", "turn:t2")))
        assertNull(TranscriptFollow.landedBelow(old, old + "activity:turn:t2"))
        assertNull(TranscriptFollow.landedBelow(emptyList(), old))
    }

    @Test
    fun jumpPillWords() {
        assertEquals("Latest", TranscriptFollow.jumpText(0))
        assertEquals("1 new message", TranscriptFollow.jumpText(1))
        assertEquals("3 new messages", TranscriptFollow.jumpText(3))
        assertEquals("99+ new messages", TranscriptFollow.jumpText(120))
    }

    @Test
    fun wordFadeSchedulesNewWordsWithStaggerAndCap() {
        val words = WordFade.schedule("Hello brave new world", settled = 6, nowMs = 1000)
        assertEquals(listOf(6 to 11, 12 to 15, 16 to 21), words.map { it.start to it.end })
        assertEquals(listOf(1000L, 1012L, 1024L), words.map { it.startMs })
        val many = WordFade.schedule((1..40).joinToString(" ") { "w$it" }, settled = 0, nowMs = 0)
        assertEquals(WordFade.MAX_DELAY_MS, many.last().startMs)
    }

    @Test
    fun wordFadeAlphaRunsOverItsDuration() {
        val word = WordFade.Word(0, 4, startMs = 100)
        assertEquals(0f, WordFade.alpha(word, 100), 0f)
        assertEquals(1f, WordFade.alpha(word, 100 + WordFade.DURATION_MS), 0f)
        val mid = WordFade.alpha(word, 100 + WordFade.DURATION_MS / 2)
        assertTrue(mid > 0.5f && mid < 1f)
        assertFalse(WordFade.finished(listOf(word), 200))
        assertTrue(WordFade.finished(listOf(word), 100 + WordFade.DURATION_MS))
    }

    @Test
    fun settledLengthIsTheCommonPrefix() {
        assertEquals(5, WordFade.settledLength("Hello", "Hello world"))
        assertEquals(2, WordFade.settledLength("**bo", "**"))
        assertEquals(0, WordFade.settledLength("", "abc"))
    }

    @Test
    fun tableColumnsStretchInProportion() {
        assertArrayEquals(intArrayOf(100, 200), TableLayout.columnWidths(intArrayOf(100, 200), minTotal = 250))
        val stretched = TableLayout.columnWidths(intArrayOf(100, 300), minTotal = 800)
        assertArrayEquals(intArrayOf(200, 600), stretched)
        assertEquals(801, TableLayout.columnWidths(intArrayOf(131, 141, 7), minTotal = 801).sum())
    }

    @Test
    fun codeBlockLabelsAndFileNames() {
        assertEquals("text", codeLanguageLabel(null))
        assertEquals("ts", codeLanguageLabel("TS"))
        assertEquals("file.txt", codeFileName(null))
        assertEquals("file.txt", codeFileName("text"))
        assertEquals("file.rs", codeFileName("rs"))
    }

    @Test
    fun longStreamingFencesStayPlainUntilClosed() {
        val long = "x".repeat(3001)
        assertFalse(shouldHighlight(MdCodeBlock("ts", long, closed = false)))
        assertTrue(shouldHighlight(MdCodeBlock("ts", long, closed = true)))
        assertTrue(shouldHighlight(MdCodeBlock("ts", "let a = 1", closed = false)))
        assertFalse(shouldHighlight(MdCodeBlock("text", "let a = 1", closed = true)))
    }

    @Test
    fun blockGapsFollowMockupV2() {
        val p = MdParagraph(listOf(MdText("a")))
        val h = MdHeading(3, listOf(MdText("h")), "h")
        val code = MdCodeBlock("ts", "x", closed = true)
        val quote = MdBlockquote(listOf(p))
        assertEquals(10.dp, blockGap(p, p))
        assertEquals(14.dp, blockGap(p, h))
        assertEquals(10.dp, blockGap(h, p))
        assertEquals(10.dp, blockGap(h, h))
        assertEquals(10.dp, blockGap(code, quote))
    }

    @Test
    fun heroCopy() {
        assertEquals("What should we do in webapp-16bf?", heroQuestion(EmptyHero("webapp-16bf")))
        assertEquals("What should we do in this folder?", heroQuestion(EmptyHero(null)))
        assertEquals("What should we do?", heroQuestion(EmptyHero("x", quick = true)))
    }

    @Test
    fun handoffSummaryDropsItsHeader() {
        assertEquals("Continue here.", handoffSummaryBody("# Conversation handoff\nContinue here."))
        assertNull(handoffSummaryBody("# Conversation handoff\n"))
        assertNull(handoffSummaryBody(null))
        assertEquals(
            "the wire preamble is not part of the card",
            "User: fix the build\nAgent: Done.",
            handoffSummaryBody(
                "# Conversation handoff\n\nYou are taking over a conversation previously handled by Claude. " +
                    "Summary of the prior conversation:\n\nUser: fix the build\nAgent: Done.",
            ),
        )
    }

    @Test
    fun sheetRowsPerMessageKind() {
        val user = TranscriptRow.User("u", "u", "hi")
        val reply = TranscriptRow.Assistant("a", "a", "done", retryOffered = true)
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.Edit, SheetAction.SelectText, SheetAction.Share, SheetAction.SaveToNotes),
            sheetActions(user, notesEnabled = true),
        )
        assertEquals(listOf(SheetAction.Copy, SheetAction.Edit, SheetAction.SelectText, SheetAction.Share), sheetActions(user, notesEnabled = false))
        // A subagent's prompt has no composer to go back to: no Edit.
        assertEquals(listOf(SheetAction.Copy, SheetAction.SelectText, SheetAction.Share), sheetActions(user, notesEnabled = false, editEnabled = false))
        // The chat's last prompt can be sent again from its own menu.
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.Edit, SheetAction.Retry, SheetAction.SelectText, SheetAction.Share),
            sheetActions(user.copy(retryOffered = true), notesEnabled = false),
        )
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.Retry, SheetAction.SelectText, SheetAction.Share, SheetAction.SaveToNotes),
            sheetActions(reply, notesEnabled = true),
        )
        assertEquals("done", copyTextOf(reply))
    }
}
