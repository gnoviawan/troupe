package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** When a turn shows its steps: by itself, by the reader's choice, and while the reader is scrolled up in it. */
class TurnFoldTest {
    private fun turn(active: Boolean = false, replied: Boolean = false) = TurnActivityItem(
        key = "activity:u1",
        items = listOf(TimelineItem.Tool("c1", WorkToolCall("c1", status = ToolCallStatus.Failed))),
        active = active,
        durationMs = null,
        attentionRequired = true,
        hasFinalResponse = replied,
    )

    private val live = turn(active = true)
    private val replied = turn(replied = true)
    private val unanswered = turn()

    private var atLiveEdge = true

    private fun TurnFold.see(turn: TurnActivityItem, parent: ParentTurn = if (turn.active) ParentTurn.Active else ParentTurn.Ended): TurnFold =
        apply { update(turn.active, turnOpensItself(turn, parent)) { atLiveEdge } }

    @Test
    fun aLiveTurnIsOpenAndFoldsToItsReplyWhateverFailed() {
        val fold = TurnFold().see(live)
        assertTrue(fold.open)
        assertFalse(fold.see(replied).open)
        assertEquals(1, failedSteps(replied.items))
    }

    @Test
    fun aRestoredTurnIsFoldedOnceItHasAReplyOrANewerTurnFollows() {
        assertFalse(TurnFold().see(replied).open)
        assertTrue(TurnFold().see(unanswered).open)
        assertFalse(TurnFold().see(unanswered, ParentTurn.Superseded).open)
    }

    @Test
    fun aTurnWithoutAReplyFoldsWhenTheNextOneStarts() {
        val fold = TurnFold().see(live).see(unanswered)
        assertTrue(fold.open)
        assertFalse(fold.see(unanswered, ParentTurn.Superseded).open)
    }

    @Test
    fun aTurnTheReaderFoldedStaysFolded() {
        val fold = TurnFold().see(live)
        fold.toggle()
        assertFalse(fold.see(live).open)
        assertFalse(fold.see(unanswered).open)
    }

    @Test
    fun reopeningALiveTurnGivesItBackToItself() {
        val fold = TurnFold().see(live)
        fold.toggle()
        fold.toggle()
        assertTrue(fold.open)
        assertFalse(fold.see(replied).open)
    }

    @Test
    fun aFinishedTurnTheReaderOpenedStaysOpen() {
        val fold = TurnFold().see(replied)
        fold.toggle()
        assertTrue(fold.see(replied, ParentTurn.Superseded).open)
    }

    @Test
    fun aTurnThatEndsUnderAReaderWaitsForThem() {
        atLiveEdge = false
        val fold = TurnFold().see(live).see(replied).see(replied)
        assertTrue(fold.open)
        assertTrue(fold.asLive)
        atLiveEdge = true
        fold.see(replied)
        assertFalse(fold.open)
        assertFalse(fold.asLive)
        atLiveEdge = false
        assertFalse(fold.see(replied).open)
    }

    @Test
    fun aWaitingTurnFoldsOnATap() {
        atLiveEdge = false
        val fold = TurnFold().see(live).see(replied)
        fold.toggle()
        assertFalse(fold.open)
        assertFalse(fold.see(replied).open)
    }

    @Test
    fun aTurnThatEndsUnansweredUnderAReaderKeepsItsRows() {
        atLiveEdge = false
        val fold = TurnFold().see(live).see(unanswered)
        assertTrue(fold.asLive)
        atLiveEdge = true
        assertTrue(fold.see(unanswered).open)
        assertFalse(fold.asLive)
    }

    @Test
    fun newStepsPushOldOnesOutOnlyWhileTheListFollows() {
        val fold = TurnFold()
        assertEquals(20, fold.hiddenSteps(count = 60, limit = 40, following = true))
        assertEquals(20, fold.hiddenSteps(count = 65, limit = 40, following = false))
        assertEquals(0, fold.hiddenSteps(count = 65, limit = 90, following = false))
        assertEquals(26, fold.hiddenSteps(count = 66, limit = 40, following = true))
    }

    @Test
    fun aSettledTurnCanKeepItsLiveRows() {
        val items = listOf("c1", "c2").map { TimelineItem.Tool(it, WorkToolCall(it, status = ToolCallStatus.Completed)) } + live.items
        assertEquals(1, stepLines(items, active = false).filterIsInstance<FoldLine>().size)
        assertEquals(3, stepLines(items, active = false, asLive = true).filterIsInstance<CallLine>().size)
    }
}
