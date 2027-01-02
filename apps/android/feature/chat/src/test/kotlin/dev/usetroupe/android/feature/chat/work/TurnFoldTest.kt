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
    fun theWorkingRowLeavesWhileTheTurnWaitsButNotUnderAReader() {
        fun TurnFold.see(turn: TurnActivityItem, waiting: Boolean) = apply { update(turn.active, turnOpensItself(turn, ParentTurn.Active), waiting) { atLiveEdge } }
        val fold = TurnFold().see(live, waiting = true)
        assertFalse(fold.headed)
        assertTrue(fold.see(live, waiting = false).headed)

        atLiveEdge = false
        assertTrue(fold.see(live, waiting = true).headed)
        atLiveEdge = true
        assertFalse(fold.see(live, waiting = true).headed)
        atLiveEdge = false
        assertFalse(fold.see(live, waiting = false).headed)
        assertFalse("nothing moves what they read when it ends", fold.see(unanswered, waiting = false).headed)
        atLiveEdge = true
        assertTrue(fold.see(unanswered, waiting = false).headed)
    }

    @Test
    fun newStepsPushOldOnesOutOnlyWhileTheListFollows() {
        val window = StepWindow()
        assertEquals(20, window.hiddenSteps(count = 60, following = true))
        assertEquals(20, window.hiddenSteps(count = 65, following = false))
        assertEquals(25, window.hiddenSteps(count = 65, following = true))
        window.showEarlier()
        assertEquals(0, window.hiddenSteps(count = 65, following = false))
    }

    @Test
    fun oneTapShowsEarlierStepsAfterTheListGrewUnderTheReader() {
        val window = StepWindow()
        assertEquals(20, window.hiddenSteps(count = 60, following = true))
        assertEquals(20, window.hiddenSteps(count = 115, following = false))
        window.showEarlier()
        assertEquals(0, window.hiddenSteps(count = 115, following = false))
    }

    @Test
    fun aSettledTurnCanKeepItsLiveRows() {
        fun steps(asLive: Boolean) = (stepLines(live.items, active = false, asLive = asLive).single() as RunLine).members.single()
        assertTrue(steps(asLive = false) is FailedLine)
        assertTrue(steps(asLive = true) is CallLine)
    }
}
