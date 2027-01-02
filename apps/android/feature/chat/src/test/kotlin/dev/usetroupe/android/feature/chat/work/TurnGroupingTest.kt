package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** `components/chat/chat-timeline.ts`, function by function. */
class TurnGroupingTest {
    private fun user(id: String, ts: Long = 0, seq: Long? = null) =
        WorkMessage.text(id, MessageRole.User, "ask $id", ts, seq)

    private fun agent(id: String, text: String, ts: Long = 0, seq: Long? = null, streaming: Boolean = false) =
        WorkMessage.text(id, MessageRole.Agent, text, ts, seq, streaming)

    private fun thought(id: String, ts: Long = 0, seq: Long? = null) =
        WorkMessage.text(id, MessageRole.Thought, "thinking $id", ts, seq)

    private fun tool(
        id: String,
        kind: ToolKind = ToolKind.Execute,
        status: ToolCallStatus = ToolCallStatus.Completed,
        ts: Long? = null,
        seq: Long? = null,
        subagent: SubagentInfo? = null,
    ) = WorkToolCall(id, title = id, kind = kind, status = status, timestamp = ts, seq = seq, subagent = subagent)

    private fun msg(m: WorkMessage) = TimelineItem.Message(m.id, m)

    private fun call(t: WorkToolCall) = TimelineItem.Tool(t.toolCallId, t)

    @Test
    fun buildTimelineOrdersSeqlessHistoryFirstThenBySeq() {
        val messages = listOf(
            user("u-live", ts = 10, seq = 5),
            user("u-old", ts = 300),
            agent("a-old", "old", ts = 100),
        )
        val tools = listOf(tool("c-live", seq = 3), tool("c-old", ts = 200))
        val switches = listOf(AgentSwitch("sw", timestamp = 0, seq = 4))
        val keys = buildTimeline(messages, tools, switches).map { it.key }
        assertEquals(listOf("a-old", "c-old", "u-old", "c-live", "sw", "u-live"), keys)
    }

    @Test
    fun buildTimelineHidesPlanRestoredChildAndStartedCalls() {
        val tools = listOf(
            tool("dispatch"),
            tool("plan").copy(planTool = true),
            tool("restored").copy(restoredSummary = true),
            tool("child").copy(parentToolCallId = "dispatch"),
            tool("orphan").copy(parentToolCallId = "gone"),
            tool("start").copy(startedDispatchId = "dispatch"),
        )
        assertEquals(listOf("dispatch", "orphan"), buildTimeline(emptyList(), tools).map { it.key })
    }

    @Test
    fun adjacentThoughtsMergeUnderTheFirstId() {
        val items = listOf(msg(thought("t1")), msg(thought("t2")), call(tool("c1")), msg(thought("t3")))
        val out = consolidateThoughtGroups(items)
        assertEquals(listOf("t1", "c1", "t3"), out.map { it.key })
        assertEquals(listOf("t1", "t2"), (out[0] as TimelineItem.ThoughtGroup).messages.map { it.id })
    }

    @Test
    fun endedTurnMovesTheFinalReplyOutOfTheActivity() {
        val items = consolidateThoughtGroups(
            listOf(
                msg(user("u1", ts = 1_000)),
                msg(thought("t1", ts = 2_000)),
                call(tool("c1", ts = 3_000)),
                msg(agent("a1", "Narration", ts = 4_000)),
                call(tool("c2", kind = ToolKind.Edit, ts = 5_000)),
                msg(agent("a2", "Final", ts = 66_000)),
            ),
        )
        val out = groupTurnActivity(items, activeTurn = false)
        assertEquals(listOf("u1", "activity:u1", "a2"), out.map { it.key })
        val activity = out[1] as TurnActivityItem
        assertEquals(listOf("t1", "c1", "a1", "c2"), activity.items.map { it.key })
        assertFalse(activity.active)
        assertEquals(65_000L, activity.durationMs)
        assertFalse(activity.attentionRequired)
        assertTrue(activity.hasFinalResponse)
        val reply = out[2] as TimelineItem.Message
        assertTrue(reply.isTurnTail)
        assertEquals("Narration\n\nFinal", reply.turnText)
        assertEquals("Worked for 1m 5s", turnActivityLabel(activity.active, activity.durationMs))
    }

    @Test
    fun liveTurnKeepsEveryAgentMessageInside() {
        val items = listOf(
            msg(user("u1", ts = 1_000)),
            call(tool("c1", status = ToolCallStatus.InProgress, ts = 2_000)),
            msg(agent("a1", "Streaming text", ts = 3_000, streaming = true)),
        )
        val out = groupTurnActivity(items, activeTurn = true)
        assertEquals(listOf("u1", "activity:u1"), out.map { it.key })
        val activity = out[1] as TurnActivityItem
        assertTrue(activity.active)
        assertNull(activity.durationMs)
        assertEquals(listOf("c1", "a1"), activity.items.map { it.key })
        // An unfinished call flags the turn; the header only turns red once the turn ends.
        assertTrue(activity.attentionRequired)
        assertEquals("Working…", turnActivityLabel(true, null))
        assertEquals("Compacting context", turnActivityLabel(true, null, opencodeStatusLine(null, "started")))
    }

    @Test
    fun onlyTheTrailingEmptyStreamingMessageStays() {
        val empty = agent("a0", "", ts = 1)
        val tail = agent("a9", "", ts = 3, streaming = true)
        val out = groupTurnActivity(listOf(msg(user("u")), msg(empty), call(tool("c")), msg(tail)), activeTurn = true)
        assertEquals(listOf("c", "a9"), (out[1] as TurnActivityItem).items.map { it.key })
    }

    @Test
    fun mediaRepliesStayOutsideEvenWhileLive() {
        val media = WorkMessage("img", MessageRole.Agent, listOf(MessageBlock.Media("image")))
        val out = groupTurnActivity(listOf(msg(user("u")), call(tool("c")), msg(media)), activeTurn = true)
        assertEquals(listOf("u", "activity:u", "img"), out.map { it.key })
        assertTrue((out[1] as TurnActivityItem).hasFinalResponse)
        val reply = out[2] as TimelineItem.Message
        assertTrue(reply.isTurnTail)
        assertNull(reply.turnText)
    }

    @Test
    fun aTextOnlyEndedTurnHasNoActivity() {
        val out = groupTurnActivity(listOf(msg(user("u")), msg(agent("a", "Hello"))), activeTurn = false)
        assertEquals(listOf("u", "a"), out.map { it.key })
    }

    @Test
    fun failedCallsFlagAttentionButSubagentsDoNot() {
        val failed = listOf(call(tool("c", status = ToolCallStatus.Failed)))
        assertTrue(activityNeedsAttention(failed))
        val sub = tool("s", status = ToolCallStatus.Failed, subagent = SubagentInfo(title = "Review"))
        assertFalse(activityNeedsAttention(listOf(call(sub))))
        assertFalse(activityNeedsAttention(listOf(call(tool("ok")))))
    }

    @Test
    fun switchMarkersCloseTheOpenTurn() {
        val items = listOf(
            msg(user("u1")),
            call(tool("c1")),
            TimelineItem.Switch("sw", AgentSwitch("sw", 0)),
            call(tool("c2")),
        )
        val out = groupTurnActivity(items, activeTurn = true)
        assertEquals(listOf("u1", "activity:u1", "sw", "activity:c2"), out.map { it.key })
        assertFalse((out[1] as TurnActivityItem).active)
        assertTrue((out[3] as TurnActivityItem).active)
    }

    @Test
    fun anEmptyLiveChatStillShowsWorking() {
        val out = groupTurnActivity(emptyList(), activeTurn = true)
        assertEquals(1, out.size)
        val activity = out[0] as TurnActivityItem
        assertEquals("activity:0", activity.key)
        assertTrue(activity.items.isEmpty())
    }

    @Test
    fun parentTurnFollowsTheLatestActivity() {
        val out = groupTurnActivity(
            listOf(msg(user("u1")), call(tool("c1")), msg(user("u2")), call(tool("c2"))),
            activeTurn = false,
        )
        val first = out[1] as TurnActivityItem
        val second = out[3] as TurnActivityItem
        assertEquals(ParentTurn.Superseded, activityParentTurn(out, first))
        assertEquals(ParentTurn.Ended, activityParentTurn(out, second))
        assertEquals(ParentTurn.Active, activityParentTurn(out, second.copy(active = true)))
    }

    @Test
    fun aSteeredMessageSplitsTheTurnButDoesNotEndIt() {
        val items = listOf(msg(user("u1")), call(tool("c1")), msg(user("s1").copy(steered = true)), call(tool("c2")))
        val running = groupTurnActivity(items, activeTurn = true)
        assertEquals(ParentTurn.Active, activityParentTurn(running, running[1] as TurnActivityItem))

        val ended = groupTurnActivity(items, activeTurn = false)
        assertEquals(ParentTurn.Ended, activityParentTurn(ended, ended[1] as TurnActivityItem))
        val next = groupTurnActivity(items + msg(user("u2")) + call(tool("c3")), activeTurn = true)
        assertEquals(ParentTurn.Superseded, activityParentTurn(next, next[1] as TurnActivityItem))
    }

    @Test
    fun planFencesNeverCountAsText() {
        val fenced = "Plan below\n```termul-plan\n- [ ] one\n```\nDone"
        assertEquals("Plan below\nDone", stripTermulPlanFences(fenced))
        val onlyFence = agent("a", "```termul-plan\n- [ ] one\n```\n")
        assertFalse(hasSubstantiveText(onlyFence))
        assertEquals("", agentText(onlyFence))
    }

    @Test
    fun subagentStatusFollowsTheTurnAndTheRecord() {
        val running = tool("s", status = ToolCallStatus.InProgress, subagent = SubagentInfo("Review"))
        assertEquals(SubagentStatus.Running, subagentStatus(running, ParentTurn.Active, agentLive = true))
        assertEquals(SubagentStatus.Stopped, subagentStatus(running, ParentTurn.Ended, agentLive = true))
        assertEquals(SubagentStatus.Stopped, subagentStatus(running, ParentTurn.Active, agentLive = false))
        val background = running.copy(
            status = ToolCallStatus.Completed,
            subagent = SubagentInfo("Review", background = true),
        )
        assertEquals(SubagentStatus.Running, subagentStatus(background, ParentTurn.Ended, agentLive = true))
        assertEquals(SubagentStatus.Done, subagentStatus(background, ParentTurn.Superseded, agentLive = true))
        val failed = running.copy(
            subagent = SubagentInfo("Review", activity = SubagentActivity.Idle, endReason = SubagentEndReason.Failed),
        )
        assertEquals(SubagentStatus.Failed, subagentStatus(failed, ParentTurn.Active, agentLive = true))
        val asking = running.copy(subagent = SubagentInfo("Review", activity = SubagentActivity.RequiresAction))
        assertTrue(isSubagentWaiting(asking, subagentStatus(asking, ParentTurn.Active, agentLive = true)))
    }

    private fun unanswered(vararg items: TimelineItem, activeTurn: Boolean = false) =
        latestUnansweredTurn(groupTurnActivity(items.toList(), activeTurn))?.let { it.key to it.text }

    @Test
    fun aTurnThatEndsInAStepIsUnansweredWithAllItsWords() {
        val first = arrayOf<TimelineItem>(msg(user("u1")), msg(agent("a1", "Looking.")), call(tool("c1")), msg(agent("a2", "Done.")), call(tool("c2")))
        assertEquals("activity:u1" to "Looking.\n\nDone.", unanswered(*first))
        assertNull("an answer is the last thing", unanswered(*first, msg(agent("a3", "All green."))))
        assertNull("it runs", unanswered(*first, activeTurn = true))
        assertEquals("the newer turn runs", "activity:u1" to "Looking.\n\nDone.", unanswered(*first, msg(user("u2")), msg(agent("b1", "On it.")), activeTurn = true))
        assertEquals("the newer turn says nothing", "activity:u1" to "Looking.\n\nDone.", unanswered(*first, msg(user("u2")), call(tool("c3"))))
        assertNull("the newer turn has an answer", unanswered(*first, msg(user("u2")), msg(agent("b1", "Yes."))))
        assertNull("no word at all", unanswered(msg(user("u1")), call(tool("c1"))))
    }

    @Test
    fun aSteeredTurnIsUnansweredAsAWhole() {
        val steer = msg(user("u2").copy(steered = true))
        assertEquals("activity:u2" to "First.", unanswered(msg(user("u1")), msg(agent("a1", "First.")), call(tool("c1")), steer, call(tool("c2"))))
        assertNull(unanswered(msg(user("u1")), msg(agent("a1", "First.")), call(tool("c1")), steer, call(tool("c2")), activeTurn = true))
        assertNull("its answer came before the steer", unanswered(msg(user("u1")), call(tool("c1")), msg(agent("a1", "Yes.")), steer, call(tool("c2"))))
    }

    @Test
    fun workTranscriptRowsKeepOnlyWorkWithItsTurnState() {
        val items = listOf(
            msg(user("u1", ts = 1_000)),
            call(tool("c1", ts = 2_000)),
            msg(agent("a1", "Done", ts = 3_000)),
            msg(user("u2", ts = 4_000)),
            call(tool("c2", ts = 5_000)),
            msg(agent("a2", "Done again", ts = 6_000)),
        )
        val rows = workTranscriptRows(groupTurnActivity(items, activeTurn = false))
        assertEquals(listOf("activity:u1", "activity:u2"), rows.map { it.key })
        val parents = rows.map { (it.work as WorkTranscriptItem).parentTurn }
        assertEquals(listOf(ParentTurn.Superseded, ParentTurn.Ended), parents)
    }
}
