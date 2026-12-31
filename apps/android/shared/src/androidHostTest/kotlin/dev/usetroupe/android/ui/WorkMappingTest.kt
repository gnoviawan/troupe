package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolCall
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.fakes.WorkFixtures.input
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.LineStat
import dev.usetroupe.android.feature.chat.work.ParentTurn
import dev.usetroupe.android.feature.chat.work.PlanPriority
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.SubagentActivity
import dev.usetroupe.android.feature.chat.work.SubagentEndReason
import dev.usetroupe.android.core.data.domain.HeldBackgroundCommands
import dev.usetroupe.android.feature.chat.work.StripStatus
import dev.usetroupe.android.feature.chat.work.SubagentStatus
import dev.usetroupe.android.feature.chat.work.TimelineItem
import dev.usetroupe.android.feature.chat.work.TurnActivityItem
import dev.usetroupe.android.feature.chat.work.WorkToolCall
import dev.usetroupe.android.feature.chat.work.WorkTranscriptItem
import dev.usetroupe.android.feature.chat.work.formatToolDuration
import dev.usetroupe.android.feature.chat.work.turnActivityLabel
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.core.data.workspace.LineCounts
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.feature.chat.work.ChangesSource
import dev.usetroupe.android.feature.chat.work.workLine

/** W2's transcript model onto F3b's work models: rows, plan, strip, changes, and the `_meta` records. */
class WorkMappingTest {
    private val settled = WorkFixtures.transcript()

    private fun chat() = Fixtures.chat(WorkFixtures.CHAT, "Add dark mode to settings")

    private fun TranscriptRow.AgentWork.payload() = work as WorkTranscriptItem

    @Test
    fun aModelIsReadOnceUntilTheNextOneComes() {
        val read = mutableListOf<TranscriptModel>()
        val calls = ModelMemo { model -> WorkMapping.subagentCalls(model).also { read += model } }
        assertNull(calls.of(null))
        val first = calls.of(settled)
        assertEquals(WorkMapping.subagentCalls(settled), first)
        assertSame(first, calls.of(settled))
        assertEquals(1, read.size)
        val next = settled.copy(items = emptyList())
        assertEquals(emptyList<WorkToolCall>(), calls.of(next))
        assertEquals(listOf(settled, next), read)
    }

    @Test
    fun textWrittenAfterATurnIsFinishedOnceTheHostIsIdle() {
        val late = TranscriptModel(
            chatId = SessionId(WorkFixtures.CHAT),
            items = listOf(TranscriptItem.AssistantText("late", 9, "late", "The build is done.", streaming = true)),
        )
        assertTrue(WorkMapping.messages(late).single().streaming)
        assertFalse(WorkMapping.messages(TranscriptFold.hostActivity(late, works = false)).single().streaming)
    }

    @Test
    fun aPrependedPageKeepsEveryRowKeyButTheLeadingTurnsWorkRow() {
        fun reply(seq: Long, text: String) = TranscriptItem.AssistantText("snapshot:agent:$seq", seq, "snapshot:agent:$seq", text, streaming = false)
        val tail = TranscriptModel(
            chatId = SessionId(WorkFixtures.CHAT),
            items = listOf(
                reply(50, "Reading the file first."),
                TranscriptItem.ToolCall(key = "tool:read-1", seq = 51, toolCallId = "read-1", title = "Read a.kt", kind = ToolKind.Read, status = ToolCallStatus.Completed),
                reply(55, "final answer"),
                TranscriptItem.UserMessage("turn:t2", 60, TurnId("t2"), listOf(ContentBlock.Text("next")), "next"),
                reply(62, "done"),
            ),
        )
        val page = TranscriptItem.UserMessage("user:seq-3", 3, null, listOf(ContentBlock.Text("earlier")), "earlier")

        val before = WorkMapping.rows(tail).map { it.key }
        val after = WorkMapping.rows(tail.copy(items = listOf(page) + tail.items)).map { it.key }

        // The tail starts mid-turn: its work row is keyed by the turn's first item until the page
        // above brings the user message. Every other row keeps its key, so the list can hold its
        // place by key; the transcript list anchors past the re-keyed row (`anchorAfterRekey`).
        assertEquals(listOf("activity:snapshot:agent:50", "snapshot:agent:55", "turn:t2", "snapshot:agent:62"), before)
        assertEquals(listOf("user:seq-3", "activity:user:seq-3", "snapshot:agent:55", "turn:t2", "snapshot:agent:62"), after)
    }

    @Test
    fun aFinishedTurnIsItsUserRowOneFoldedActivityAndTheReply() {
        val rows = WorkMapping.rows(settled)
        assertEquals(listOf("turn:t2", "activity:turn:t2", "msg:agent:m2"), rows.map { it.key })

        val user = rows[0] as TranscriptRow.User
        assertEquals("t2", user.messageId)
        val reply = rows[2] as TranscriptRow.Assistant
        assertTrue(reply.turnTail)
        assertTrue(reply.lastReply)
        assertFalse(reply.streaming)
        assertEquals("m2", reply.messageId)

        val work = (rows[1] as TranscriptRow.AgentWork).payload()
        assertEquals(ParentTurn.Ended, work.parentTurn)
        val activity = work.item as TurnActivityItem
        assertFalse(activity.active)
        assertTrue(activity.hasFinalResponse)
        assertFalse(activity.attentionRequired)
        // The thought, then every card in log order; the plan never becomes a step.
        assertEquals(
            listOf("msg:thought:th1", "read-1", "search-1", WorkFixtures.DISPATCH, "edit-1", "edit-2", "run-1"),
            activity.items.map { it.key },
        )
        assertTrue(activity.items[0] is TimelineItem.ThoughtGroup)
    }

    @Test
    fun aFinishedTurnReadsWorkedForItsSpanAndASettledCardItsDuration() {
        val model = TranscriptModel(
            chatId = SessionId(WorkFixtures.CHAT),
            items = listOf(
                TranscriptItem.UserMessage("turn:t1", 1, TurnId("t1"), listOf(ContentBlock.Text("go")), "go", atMs = 1_000),
                TranscriptItem.ToolCall(
                    key = "tool:run-1",
                    seq = 2,
                    toolCallId = "run-1",
                    title = "Run the tests",
                    kind = ToolKind.Execute,
                    status = ToolCallStatus.Completed,
                    atMs = 20_000,
                    endedAtMs = 24_200,
                ),
                TranscriptItem.AssistantText("msg:agent:3", 3, null, "All green.", streaming = false, atMs = 66_000),
            ),
            completedTurns = setOf(TurnId("t1")),
        )

        val activity = WorkMapping.rows(model)
            .filterIsInstance<TranscriptRow.AgentWork>()
            .single()
            .payload()
            .item as TurnActivityItem

        assertEquals(65_000L, activity.durationMs)
        assertEquals("Worked for 1m 5s", turnActivityLabel(activity.active, activity.durationMs))
        val card = WorkMapping.toolCalls(model).single()
        assertEquals("4.2s", formatToolDuration(card.observedEndedAt!! - card.timestamp!!))
    }

    @Test
    fun aTurnWithoutStampsReadsWorkedAndARestoredCardHasNoDuration() {
        val model = TranscriptModel(
            chatId = SessionId(WorkFixtures.CHAT),
            items = listOf(
                TranscriptItem.UserMessage("turn:t1", 1, TurnId("t1"), listOf(ContentBlock.Text("go")), "go"),
                TranscriptItem.ToolCall(
                    key = "tool:run-1",
                    seq = 2,
                    toolCallId = "run-1",
                    title = "Run the tests",
                    kind = ToolKind.Execute,
                    status = ToolCallStatus.Completed,
                    atMs = 20_000,
                ),
                TranscriptItem.AssistantText("msg:agent:3", 3, null, "All green.", streaming = false),
            ),
            completedTurns = setOf(TurnId("t1")),
        )

        val activity = WorkMapping.rows(model)
            .filterIsInstance<TranscriptRow.AgentWork>()
            .single()
            .payload()
            .item as TurnActivityItem

        assertNull(activity.durationMs)
        assertEquals("Worked", turnActivityLabel(activity.active, activity.durationMs))
        assertNull(WorkMapping.toolCalls(model).single().observedEndedAt)
    }

    @Test
    fun toolCardsKeepTheirInputContentAndTheSubagentRecord() {
        val calls = WorkMapping.toolCalls(settled).associateBy { it.toolCallId }
        assertEquals(ToolKind.Execute, calls.getValue("run-1").kind)
        assertEquals(input("command" to "bun test src/settings"), calls.getValue("run-1").rawInput)
        assertTrue(calls.getValue("edit-1").content.single() is ToolCallContent.Diff)
        assertNull("a live edit carries its diff, not a stat", calls.getValue("edit-1").diffStat)

        val record = calls.getValue(WorkFixtures.DISPATCH).subagent
        assertNotNull(record)
        record!!
        assertEquals("Check theme contrast", record.title)
        assertEquals(SubagentActivity.Idle, record.activity)
        assertEquals(SubagentEndReason.Completed, record.endReason)
        assertEquals(Fixtures.NOW - 120_000, record.startedAt)
        assertEquals(Fixtures.NOW - 72_000, record.endedAt)
        assertTrue(record.liveProgress)
        assertTrue(record.canStop)
        // Settled: the first line of what the subagent wrote.
        assertEquals("Checked 14 colour tokens against the dark palette.", record.detail)
    }

    @Test
    fun thePlanIsTheNewestOne() {
        val plan = WorkMapping.plan(settled)
        assertEquals(4, plan.size)
        assertEquals(listOf(PlanStatus.Completed, PlanStatus.Completed, PlanStatus.Completed, PlanStatus.Pending), plan.map { it.status })
        assertEquals(PlanPriority.High, plan[0].priority)
        assertEquals("Add a test for the reload", plan[3].content)
        assertTrue(WorkMapping.plan(settled.copy(items = settled.items.filterNot { it is TranscriptItem.Plan })).isEmpty())
    }

    @Test
    fun theStripCountsTheTurnsSubagentsAndTheFilesItChanged() {
        val work = WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW)
        val subagent = work.subagents.single()
        assertEquals(WorkFixtures.DISPATCH, subagent.toolCallId)
        assertEquals(SubagentStatus.Done, subagent.status)
        assertEquals(48_000L, subagent.elapsedMs)
        assertFalse("a settled subagent has nothing to stop", subagent.canStop)

        val changes = work.changes
        assertEquals(listOf(WorkFixtures.SETTINGS, WorkFixtures.THEME_CHOICE), changes.files.map { it.path })
        assertEquals(listOf("src/settings", "src/settings"), changes.files.map { it.dir })
        // The second file was written whole: the chat created it.
        assertEquals(listOf(ChangedFileStatus.Modified, ChangedFileStatus.Added), changes.files.map { it.status })
        assertEquals(7, changes.files[1].added)
        assertEquals(0, changes.files[1].removed)
        assertFalse(work.canOpenFiles)
        assertTrue("files never opened carry the blue dot", changes.files.all { it.unseen })
        assertEquals(StripStatus.Idle, work.status)
        assertEquals("the way into Work once the turn is over", "2 files changed", work.workLine()?.text)

        val first = changes.files.first()
        val seen = mapOf(first.path to WorkMapping.fileStamp(first))
        val after = WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, seen = seen)
        assertEquals(listOf(false, true), after.changes.files.map { it.unseen })
        // The file changes again: the dot comes back.
        val stale = mapOf(first.path to WorkMapping.fileStamp(first.copy(added = first.added - 1)))
        assertTrue(WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, seen = stale).changes.files.first().unseen)
        val quick = WorkMapping.work(settled, chat().copy(quick = true), agentLive = true, canControl = true, nowMs = Fixtures.NOW)
        assertTrue("quick chats hide Changes", quick.changes.hidden)
        assertEquals("1 subagent", quick.workLine()?.text)
    }

    @Test
    fun theStripSaysWhatRunsNowAndWhatFailed() {
        fun withRun(status: ToolCallStatus) = settled.items.map { item ->
            if (item is TranscriptItem.ToolCall && item.toolCallId == "run-1") item.copy(status = status, atMs = Fixtures.NOW - 5_000) else item
        }
        val failed = settled.copy(items = withRun(ToolCallStatus.Failed))
        assertEquals(StripStatus.Failed("bun test src/settings failed"), WorkMapping.work(failed, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW).status)

        val running = settled.copy(
            items = withRun(ToolCallStatus.InProgress).filterNot { it is TranscriptItem.AssistantText && it.key == "msg:agent:m2" },
            runState = RunState.Running,
            completedTurns = emptySet(),
            openTurn = TurnId("t2"),
        )
        assertEquals(
            StripStatus.Working("Running tests", Fixtures.NOW - 5_000),
            WorkMapping.work(running, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW).status,
        )
    }

    @Test
    fun backgroundCommandsFollowTheLiveAgent() {
        val agent = AgentId("agent-1")
        val snapshot = HeldBackgroundCommands(agent, 3, emptyList())
        val live = HeldBackgroundCommands(agent, 5, emptyList())
        assertEquals(live, WorkMapping.backgroundCommandsFor(agent, snapshot, live))
        assertEquals(snapshot, WorkMapping.backgroundCommandsFor(agent, snapshot, live.copy(revision = 1)))
        assertEquals(snapshot, WorkMapping.backgroundCommandsFor(agent, snapshot, HeldBackgroundCommands(AgentId("agent-2"), 9, emptyList())))
        assertEquals(null, WorkMapping.backgroundCommandsFor(null, snapshot, live))
    }

    @Test
    fun aLiveTurnKeepsEveryReplyInsideItsOpenActivity() {
        val running = settled.copy(
            items = settled.items.map { item ->
                if (item is TranscriptItem.ToolCall && item.toolCallId == WorkFixtures.DISPATCH) {
                    item.copy(status = ToolCallStatus.InProgress, meta = WorkFixtures.subagentMeta(activity = "running", reason = null, endedAt = null))
                } else {
                    item
                }
            },
            runState = RunState.Running,
            completedTurns = emptySet(),
            openTurn = TurnId("t2"),
        )
        assertTrue(WorkMapping.needsClock(running))
        val rows = WorkMapping.rows(running)
        assertEquals(listOf("turn:t2", "activity:turn:t2"), rows.map { it.key })
        val work = (rows[1] as TranscriptRow.AgentWork).payload()
        assertEquals(ParentTurn.Active, work.parentTurn)
        assertTrue((work.item as TurnActivityItem).active)

        val live = WorkMapping.work(running, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, stopping = setOf(WorkFixtures.DISPATCH))
        val row = live.subagents.single()
        assertEquals(SubagentStatus.Running, row.status)
        assertEquals(120_000L, row.elapsedMs)
        assertTrue(row.canStop)
        assertTrue(row.stopping)
        val viewer = WorkMapping.work(running, chat(), agentLive = true, canControl = false, nowMs = Fixtures.NOW)
        assertFalse("a view-only device cannot stop a subagent", viewer.subagents.single().canStop)
        val dead = WorkMapping.work(running, chat(), agentLive = false, canControl = false, nowMs = Fixtures.NOW)
        assertEquals("no live agent, nothing still runs", SubagentStatus.Stopped, dead.subagents.single().status)
        assertTrue("a live turn says it works", live.status is StripStatus.Working)
        assertFalse(WorkMapping.needsClock(settled))
    }

    @Test
    fun childCallsPlanWritesStartCallsAndRestoredSummariesNeverBecomeSteps() {
        val dispatchRunning = WorkFixtures.subagentMeta(activity = "running", reason = null, endedAt = null)
        val child = TranscriptItem.ToolCall(
            key = "tool:child-1",
            seq = 6,
            toolCallId = "child-1",
            title = "Read tokens.css",
            kind = ToolKind.Read,
            status = ToolCallStatus.Completed,
            locations = listOf(ToolCallLocation("${WorkFixtures.CWD}/src/theme/tokens.css")),
            meta = buildJsonObject { putJsonObject("claudeCode") { put("parentToolUseId", WorkFixtures.DISPATCH) } },
        )
        val todo = TranscriptItem.ToolCall(
            key = "tool:todo-1",
            seq = 7,
            toolCallId = "todo-1",
            title = "Update todos",
            kind = ToolKind.Other,
            status = ToolCallStatus.Completed,
            meta = buildJsonObject { putJsonObject("claudeCode") { put("toolName", "TodoWrite") } },
        )
        val start = TranscriptItem.ToolCall(
            key = "tool:start-1",
            seq = 8,
            toolCallId = "start-1",
            title = "mcp__troupe__subagent_start",
            kind = ToolKind.Other,
            status = ToolCallStatus.Completed,
            content = listOf(ToolCallContent.Content(ContentBlock.Text("{\"subagentId\":\"sess-c2-sub-a\"}"))),
        )
        val restored = TranscriptItem.ToolCall(
            key = "tool:old-edit",
            seq = 9,
            toolCallId = "old-edit",
            title = "Edit README.md",
            kind = ToolKind.Edit,
            status = ToolCallStatus.Completed,
            locations = listOf(ToolCallLocation("README.md")),
            added = 3,
            removed = 1,
            restored = true,
        )
        val dispatch = TranscriptItem.ToolCall(
            key = "tool:${WorkFixtures.DISPATCH}",
            seq = 5,
            toolCallId = WorkFixtures.DISPATCH,
            title = "Check theme contrast",
            kind = ToolKind.Other,
            status = ToolCallStatus.InProgress,
            meta = dispatchRunning,
        )
        val user = settled.items.first()
        val model = TranscriptModel(
            chatId = SessionId(WorkFixtures.CHAT),
            items = listOf(user, dispatch, child, todo, start, restored),
            runState = RunState.Running,
            openTurn = TurnId("t2"),
        )
        val projection = WorkMapping.project(model)
        val activity = projection.timeline.filterIsInstance<TurnActivityItem>().single()
        assertEquals(listOf(WorkFixtures.DISPATCH), activity.items.map { it.key })

        val calls = projection.calls.associateBy { it.toolCallId }
        assertEquals(WorkFixtures.DISPATCH, calls.getValue("child-1").parentToolCallId)
        assertTrue(calls.getValue("todo-1").planTool)
        assertEquals(WorkFixtures.DISPATCH, calls.getValue("start-1").startedDispatchId)
        assertEquals(LineStat(3, 1), calls.getValue("old-edit").diffStat)
        // While running, the detail line is the tool count and the newest child call.
        assertEquals("1 tool · Read tokens.css", calls.getValue(WorkFixtures.DISPATCH).subagent?.detail)
        val script = child.copy(
            key = "tool:child-2",
            seq = 7,
            toolCallId = "child-2",
            title = "cd /srv/shop && date -u; time bun test src/upload | tail -20",
            kind = ToolKind.Execute,
            locations = emptyList(),
        )
        fun detailWith(step: TranscriptItem.ToolCall) =
            WorkMapping.project(model.copy(items = model.items + step)).calls.first { it.toolCallId == WorkFixtures.DISPATCH }.subagent?.detail
        assertEquals("a command is said in a word", "2 tools · Running tests", detailWith(script.copy(status = ToolCallStatus.InProgress)))
        assertEquals("2 tools · Ran tests", detailWith(script))

        // A restored summary still counts as a changed file, resolved against the chat's folder.
        val files = WorkMapping.changedFiles(projection.calls, WorkFixtures.CWD)
        assertEquals(listOf("${WorkFixtures.CWD}/README.md"), files.map { it.path })
        assertEquals("", files.single().dir)
        assertEquals(3, files.single().added)
    }

    // ---- Changes from git (C3) ---------------------------------------------------------------

    private val settingsRel = WorkFixtures.SETTINGS.removePrefix(WorkFixtures.CWD + "/")

    @Test
    fun inARepositoryTheChangesAreGitsUncommittedFilesThatThisChatTouched() {
        val git = GitChanges.Ready(
            root = WorkFixtures.CWD,
            files = listOf(
                GitChangedFile(settingsRel, ChangedFileStatus.Modified, added = 3, removed = 1),
                GitChangedFile("README.md", ChangedFileStatus.Modified, added = 1, removed = 1),
            ),
        )
        val work = WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, git = git)
        assertEquals(ChangesSource.Git, work.changes.source)
        // The chat also created use-theme-choice.ts, but git no longer lists it (committed): it drops out.
        assertEquals(listOf(WorkFixtures.SETTINGS), work.changes.files.map { it.path })
        assertEquals(3 to 1, work.changes.added to work.changes.removed)
        assertEquals(listOf(true), work.changes.files.map { it.unseen })
        assertEquals("1 file changed", work.workLine()?.text)
        assertTrue(work.changes.canDiscard)
        assertFalse("a viewer cannot discard", WorkMapping.work(settled, chat(), agentLive = true, canControl = false, nowMs = Fixtures.NOW, git = git).changes.canDiscard)
    }

    @Test
    fun whileGitIsReadTheListIsEmptyAndWithoutARepositoryItIsTheChatsOwnEdits() {
        val loading = WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, git = GitChanges.Loading)
        assertTrue(loading.changes.files.isEmpty())
        assertEquals(0, loading.workLine()?.files)
        val none = WorkMapping.work(settled, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW, git = GitChanges.Unavailable)
        assertEquals(ChangesSource.Session, none.changes.source)
        assertEquals(listOf(WorkFixtures.SETTINGS, WorkFixtures.THEME_CHOICE), none.changes.files.map { it.path })
        assertFalse("discard needs git", none.changes.canDiscard)
    }

    @Test
    fun gitRowsShowTheWorkingTreeStateAndTheStatsCounts() {
        val rows = WorkMapping.gitChangedFiles(
            listOf(
                GitStatusEntry("new.ts", GitFileStatus.Added, staged = true),
                GitStatusEntry("new.ts", GitFileStatus.Modified, staged = false),
                GitStatusEntry("gone.ts", GitFileStatus.Modified, staged = true),
                GitStatusEntry("gone.ts", GitFileStatus.Deleted, staged = false),
                GitStatusEntry("edit.ts", GitFileStatus.Modified, staged = false),
            ),
            GitDiffStat(5, 2, mapOf("new.ts" to LineCounts(4, 0), "edit.ts" to LineCounts(1, 2)), WorkFixtures.CWD),
        )
        assertEquals(listOf("new.ts", "gone.ts", "edit.ts"), rows.map { it.path })
        assertEquals(listOf(ChangedFileStatus.Added, ChangedFileStatus.Deleted, ChangedFileStatus.Modified), rows.map { it.status })
        assertEquals("a path the stat does not list counts 0", listOf(4, 0, 1), rows.map { it.added })
    }

    @Test
    fun aCancelledTurnIsStoppedUntilTheNextPrompt() {
        val agent = AgentId("agent-1")
        val id = SessionId(WorkFixtures.CHAT)
        var model = TranscriptModel(chatId = id)
        model = TranscriptFold.apply(model, 1, SessionEvent.UserPrompt(agent, id, TurnId("t1"), listOf(ContentBlock.Text("Fix it"))))
        model = TranscriptFold.apply(model, 2, SessionEvent.PromptCompleted(agent, id, StopReason.Cancelled, TurnId("t1")))
        assertTrue(model.stopped)
        model = TranscriptFold.apply(model, 3, SessionEvent.UserPrompt(agent, id, TurnId("t2"), listOf(ContentBlock.Text("Again"))))
        assertFalse(model.stopped)
        model = TranscriptFold.apply(model, 4, SessionEvent.PromptCompleted(agent, id, StopReason.EndTurn, TurnId("t2")))
        assertFalse(model.stopped)
    }

    @Test
    fun theGitRefreshKeyMovesWhenAChangeOrCommandSettles() {
        val running = settled.copy(
            items = settled.items.map { item ->
                if (item is TranscriptItem.ToolCall && item.toolCallId == "run-1") item.copy(status = ToolCallStatus.InProgress) else item
            },
        )
        val before = WorkMapping.gitRefreshKey(running, WorkMapping.project(running).calls)
        val after = WorkMapping.gitRefreshKey(settled, WorkMapping.project(settled).calls)
        assertTrue("the command settling reads git again", before != after)
        assertEquals("", WorkMapping.gitRefreshKey(null, emptyList()))
    }

    @Test
    fun theFoldKeepsWhatTheWorkRowsReadAndMergesMetaUpdates() {
        val agent = AgentId("agent-1")
        val chat = SessionId(WorkFixtures.CHAT)
        val claude = buildJsonObject { putJsonObject("claudeCode") { put("toolName", "Task") } }
        var model = TranscriptModel(chatId = chat)
        model = TranscriptFold.apply(
            model,
            1,
            SessionEvent.ToolCallStarted(
                agent,
                chat,
                ToolCall(
                    toolCallId = WorkFixtures.DISPATCH,
                    title = "Check theme contrast",
                    kind = ToolKind.Other,
                    status = ToolCallStatus.InProgress,
                    rawInput = input("description" to "Check theme contrast"),
                    meta = claude,
                ),
            ),
        )
        model = TranscriptFold.apply(
            model,
            2,
            SessionEvent.ToolCallUpdated(agent, chat, ToolCallUpdate(toolCallId = WorkFixtures.DISPATCH, status = ToolCallStatus.Completed, meta = WorkFixtures.subagentMeta())),
        )
        val card = model.items.single() as TranscriptItem.ToolCall
        assertEquals(input("description" to "Check theme contrast"), card.rawInput)
        val meta = card.meta as JsonObject
        assertEquals("the update's record joins the card", setOf("claudeCode", WorkMapping.SUBAGENT_META), meta.keys)
        assertEquals("Task", meta.getValue("claudeCode").jsonObject["toolName"]?.toString()?.trim('"'))
        assertEquals(WorkFixtures.SUBAGENT_ID, WorkMapping.subagentId(card.meta))
        assertEquals(SubagentStatus.Done, WorkMapping.work(model, chat(), agentLive = true, canControl = true, nowMs = Fixtures.NOW).subagents.single().status)
    }

    @Test
    fun pathsResolveAgainstTheChatFolderAsTheWebDoes() {
        assertEquals("/w/src/a.ts", WorkMapping.resolveFilePath("./src//a.ts", "/w"))
        assertEquals("/w/a.ts", WorkMapping.resolveFilePath("src/../a.ts", "/w/"))
        assertEquals("C:/w/a.ts", WorkMapping.resolveFilePath("c:\\w\\a.ts", "/x"))
        assertEquals("src/a.ts", WorkMapping.resolveFilePath("src/a.ts", ""))
        assertEquals("src", WorkMapping.dirName("/w/src/a.ts", "/w"))
        assertEquals("/other", WorkMapping.dirName("/other/a.ts", "/w"))
        assertEquals("plan", WorkMapping.planToolLeaf("mcp__server__plan"))
        assertEquals("todo_write", WorkMapping.planToolLeaf("server:Todo-Write"))
    }
}
