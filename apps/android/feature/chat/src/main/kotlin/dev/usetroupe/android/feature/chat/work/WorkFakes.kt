package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.core.model.BackgroundCommand
import dev.usetroupe.android.core.model.BackgroundCommandState
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject

/** A chat's work as the transcript would hand it over: grouped turn items plus the chrome state. */
data class WorkFake(
    val state: ChatWorkUiState,
    val items: List<TurnTimelineItem>,
)

/** The turn's activity group in a fake, with where its turn stands. */
fun WorkFake.activity(): Pair<TurnActivityItem, ParentTurn>? {
    val group = items.lastOrNull { it is TurnActivityItem } as? TurnActivityItem ?: return null
    return group to activityParentTurn(items, group)
}

/**
 * Realistic work states for previews and screenshot tests, mirroring the PWA captures
 * (`09-plan-expanded`, `12a-busy-dock-plan-changes-pill`, `13a-subagents-running`,
 * `13b-subagents-sheet`). Every transcript runs the real grouping pipeline.
 */
object WorkFakes {
    const val NOW = 1_766_140_000_000L

    private fun turn(messages: List<WorkMessage>, tools: List<WorkToolCall>, active: Boolean): List<TurnTimelineItem> =
        groupTurnActivity(consolidateThoughtGroups(buildTimeline(messages, tools)), active)

    private fun input(vararg pairs: Pair<String, String>) = buildJsonObject {
        pairs.forEach { (k, v) -> put(k, JsonPrimitive(v)) }
    }

    private fun lines(prefix: String, count: Int) = (1..count).joinToString("\n") { "$prefix $it" }

    // Plan (09, 12a).
    val planEntries = listOf(
        PlanItem("Read the auth module", PlanStatus.Completed, PlanPriority.High),
        PlanItem("Add the token store", PlanStatus.Completed, PlanPriority.High),
        PlanItem("Wire the session refresh", PlanStatus.Completed, PlanPriority.Medium),
        PlanItem("Cover login with tests", PlanStatus.InProgress, PlanPriority.Medium),
        PlanItem("Update the changelog", PlanStatus.Pending, PlanPriority.Low),
    )

    // 12a: a running turn that created 1 file and edited 2, +17 −2.
    private val dockUser = WorkMessage.text("u-dock", MessageRole.User, "[DOCK] [DURATION:120] Add login tests and refresh-token handling", NOW - 42_000, 1)

    private val createTest = WorkToolCall(
        toolCallId = "e-create",
        title = "Write session.test.ts",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        content = listOf(ToolCallContent.Diff("src/auth/session.test.ts", null, lines("expect(refresh()).toBe", 12))),
        locations = listOf(ToolCallLocation("src/auth/session.test.ts")),
        timestamp = NOW - 38_000,
        seq = 2,
    )

    private val editStore = WorkToolCall(
        toolCallId = "e-store",
        title = "Edit token-store.ts",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        content = listOf(
            ToolCallContent.Diff(
                "src/auth/token-store.ts",
                "export class TokenStore {\n  get() { return this.token }\n}",
                "export class TokenStore {\n  get() { return this.token }\n  refresh() { return this.client.refresh() }\n  clear() { this.token = null }\n  expiresAt() { return this.exp }\n}",
            ),
        ),
        locations = listOf(ToolCallLocation("src/auth/token-store.ts", 3)),
        timestamp = NOW - 34_000,
        seq = 3,
    )

    private val editSession = WorkToolCall(
        toolCallId = "e-session",
        title = "Edit session.ts",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        content = listOf(
            ToolCallContent.Diff(
                "src/auth/session.ts",
                "import { login } from './api'\nconst session = login()\nexport default session",
                "import { login } from './api'\nimport { TokenStore } from './token-store'\nconst store = new TokenStore()\nexport default store",
            ),
        ),
        locations = listOf(ToolCallLocation("src/auth/session.ts", 2)),
        timestamp = NOW - 30_000,
        seq = 4,
    )

    private val dockNarration = WorkMessage.text(
        "a-dock",
        MessageRole.Agent,
        "The token store now refreshes on expiry and the session reads from it. I added a test file " +
            "for login and refresh, and I am running it next to check the retry path and the logout " +
            "case before I touch the changelog.",
        NOW - 20_000,
        5,
        streaming = true,
    )

    val dockFiles = listOf(
        ChangedFile("src/auth/session.test.ts", "src/auth", added = 12, status = ChangedFileStatus.Untracked),
        ChangedFile("src/auth/token-store.ts", "src/auth", added = 3, status = ChangedFileStatus.Modified),
        ChangedFile("src/auth/session.ts", "src/auth", added = 2, removed = 2, status = ChangedFileStatus.Modified),
    )

    val busyDock = WorkFake(
        state = ChatWorkUiState(
            plan = PlanUiState(planEntries),
            rail = StatusRailUiState(changes = ChangesUiState(files = dockFiles, canDiscard = true, turnActive = true, hasNew = true)),
            nowMs = NOW,
        ),
        items = turn(listOf(dockUser, dockNarration), listOf(createTest, editStore, editSession), active = true),
    )

    val planExpanded = busyDock.copy(
        state = busyDock.state.copy(plan = PlanUiState(planEntries, defaultCollapsed = false), rail = StatusRailUiState()),
    )

    // 13a / 13b: two background reviewers running.
    private val reviewUser = WorkMessage.text("u-review", MessageRole.User, "[SUBAGENTS:60] Review the auth module with two reviewers", NOW - 12_000, 1)

    private val reviewNarration = WorkMessage.text("a-review", MessageRole.Agent, "I will run two reviewers in the background.", NOW - 11_000, 2)

    private fun reviewer(id: String, title: String, detail: String, seq: Long) = WorkToolCall(
        toolCallId = id,
        title = title,
        kind = ToolKind.Other,
        status = ToolCallStatus.InProgress,
        timestamp = NOW - 10_000,
        seq = seq,
        subagent = SubagentInfo(
            title = title,
            activity = SubagentActivity.Running,
            canStop = true,
            startedAt = NOW - 10_000,
            detail = detail,
        ),
    )

    private val reviewStore = reviewer("s-store", "Review the store", "Read chat.ts · 3 tools", 3)
    private val reviewHost = reviewer("s-host", "Review the host", "Read client.rs · 2 tools", 4)

    private fun subagentsFake(nowMs: Long, store: WorkToolCall, host: WorkToolCall): WorkFake {
        val calls = listOf(store, host)
        return WorkFake(
            state = ChatWorkUiState(
                rail = StatusRailUiState(
                    subagents = calls.map { subagentRowState(it, SubagentStatus.Running, nowMs) },
                ),
                nowMs = nowMs,
            ),
            items = turn(listOf(reviewUser, reviewNarration), calls, active = true),
        )
    }

    val subagentsRunning = subagentsFake(NOW - 2_000, reviewStore, reviewHost)

    val subagentsSheet = subagentsFake(
        NOW,
        reviewStore.copy(subagent = reviewStore.subagent?.copy(detail = "Read chat.ts · 4 tools")),
        reviewHost.copy(subagent = reviewHost.subagent?.copy(detail = "Read client.rs · 3 tools")),
    )

    // A finished turn: 1m 5s, the reply below, the activity folded.
    private val doneUser = WorkMessage.text("u-done", MessageRole.User, "Run the auth tests", NOW - 70_000, 1)
    private val doneThought = WorkMessage.text("t-done", MessageRole.Thought, "The suite lives under **src/auth**. Run it with `bun test` first.", NOW - 69_000, 2)

    private val runTests = WorkToolCall(
        toolCallId = "x-tests",
        title = "bun test src/auth",
        kind = ToolKind.Execute,
        status = ToolCallStatus.Completed,
        rawInput = input("command" to "bun test src/auth"),
        terminalOutput = "bun test v1.3.4\n\nsrc/auth/session.test.ts:\n✓ logs in [4.12ms]\n✓ refreshes an expired token [1.88ms]\n✓ clears on logout [0.41ms]\n\n 3 pass\n 0 fail\nRan 3 tests across 1 file. [182.00ms]",
        terminalExitCode = 0,
        timestamp = NOW - 66_000,
        observedEndedAt = NOW - 63_600,
        seq = 3,
    )

    private val readSession = WorkToolCall(
        toolCallId = "r-session",
        title = "Read session.ts",
        kind = ToolKind.Read,
        status = ToolCallStatus.Completed,
        rawInput = input("file_path" to "src/auth/session.ts"),
        locations = listOf(ToolCallLocation("src/auth/session.ts")),
        timestamp = NOW - 64_000,
        seq = 4,
    )

    private val doneReply = WorkMessage.text("a-done", MessageRole.Agent, "All 3 auth tests pass.", NOW - 5_000, 6)

    val turnDone = WorkFake(
        state = ChatWorkUiState(nowMs = NOW),
        items = turn(listOf(doneUser, doneThought, doneReply), listOf(runTests, editStore.copy(seq = 4), readSession.copy(seq = 5)), active = false)
            .let { items ->
                // Pin the timing the PWA would show: started at the first item, ended at the reply.
                items.map { if (it is TurnActivityItem) it.copy(durationMs = 65_000) else it }
            },
    )

    // A turn that ended on a failed command: folded, "needs attention".
    val failedCommand = WorkToolCall(
        toolCallId = "x-lint",
        title = "bun run lint",
        kind = ToolKind.Execute,
        status = ToolCallStatus.Failed,
        rawInput = input("command" to "bun run lint"),
        terminalOutput = "src/auth/session.ts:4:7 lint/style/useConst\n  × This let declares a variable that is only assigned once.\n\nFound 1 error.",
        terminalExitCode = 1,
        timestamp = NOW - 9_000,
        observedEndedAt = NOW - 7_800,
        seq = 3,
    )

    val turnAttention = WorkFake(
        state = ChatWorkUiState(nowMs = NOW),
        items = turn(
            listOf(WorkMessage.text("u-lint", MessageRole.User, "Lint the auth module", NOW - 10_000, 1)),
            listOf(failedCommand),
            active = false,
        ).map { if (it is TurnActivityItem) it.copy(durationMs = 4_000) else it },
    )

    // A long turn: 45 reads, so the step window hides the first 5.
    val turnLong = WorkFake(
        state = ChatWorkUiState(nowMs = NOW),
        items = turn(
            listOf(
                WorkMessage.text("u-long", MessageRole.User, "Map the repo", NOW - 200_000, 1),
                WorkMessage.text("a-long-0", MessageRole.Agent, "Reading every module first.", NOW - 199_000, 2),
            ) + (1..44).map { i ->
                WorkMessage.text("a-long-$i", MessageRole.Agent, "Module $i read.", NOW - 199_000 + i * 2_000L + 1_000, 3L + i * 2 + 1)
            },
            (1..44).map { i ->
                readSession.copy(toolCallId = "r-$i", rawInput = input("file_path" to "src/mod$i.ts"), seq = 3L + i * 2, timestamp = NOW - 199_000 + i * 2_000L)
            },
            active = true,
        ),
    )

    // Single cards.
    val runningCommand = runTests.copy(
        toolCallId = "x-dev",
        title = "bun run dev",
        status = ToolCallStatus.InProgress,
        rawInput = input("command" to "bun run dev"),
        terminalOutput = "\$ vite\n  VITE v6.0.3  ready in 412 ms\n  ➜  Local:   http://localhost:5173/",
        terminalExitCode = null,
        observedEndedAt = null,
        timestamp = NOW - 75_000,
    )

    val commandDone = runTests
    val readCall = readSession
    val editCall = editStore
    val createCall = createTest

    val backgroundCommands = listOf(
        BackgroundCommand("x-dev", "Dev server", "bun run dev", NOW - 75_000, BackgroundCommandState.Running),
        BackgroundCommand("x-watch", "Type check", "bun x tsc --watch --noEmit", NOW - 140_000, BackgroundCommandState.Ended, NOW - 20_000),
        BackgroundCommand("x-build", "Build", "bun run build", NOW - 300_000, BackgroundCommandState.Ended, NOW - 252_000),
    )

    val thoughtsStreaming = listOf(
        WorkMessage.text(
            "t-1",
            MessageRole.Thought,
            "The refresh path races the logout. If **clear()** runs while a refresh is in flight, the " +
                "store writes the new token back.\nGuard it with a generation counter, then check `session.ts` " +
                "for the same pattern.\nThe tests should cover both orders.",
            NOW - 3_000,
            streaming = true,
        ),
    )

    val thoughtsSettled = thoughtsStreaming.map { it.copy(streaming = false) }

    // Status sheets.
    private val manyFiles = dockFiles + listOf(
        ChangedFile("src/auth/api.ts", "src/auth", added = 8, removed = 1, status = ChangedFileStatus.Modified),
        ChangedFile("src/auth/legacy.ts", "src/auth", removed = 42, status = ChangedFileStatus.Deleted),
        ChangedFile("src/auth/types.ts", "src/auth/models", status = ChangedFileStatus.Renamed),
    )

    val changesRows = ChatWorkUiState(
        rail = StatusRailUiState(changes = ChangesUiState(files = manyFiles, canDiscard = true)),
        nowMs = NOW,
    )

    val changesLoading = ChatWorkUiState(rail = StatusRailUiState(changes = ChangesUiState(phase = ChangesPhase.Loading)), nowMs = NOW)

    val changesEmpty = ChatWorkUiState(rail = StatusRailUiState(changes = ChangesUiState()), nowMs = NOW)

    val changesError = ChatWorkUiState(
        rail = StatusRailUiState(
            changes = ChangesUiState(files = dockFiles, error = "fatal: not a git repository (or any of the parent directories): .git", gitFailed = true),
        ),
        nowMs = NOW,
    )

    val changesConfirm = ChatWorkUiState(
        rail = StatusRailUiState(changes = ChangesUiState(files = dockFiles, canDiscard = true)),
        nowMs = NOW,
    )

    val changesDiscarding = ChatWorkUiState(
        rail = StatusRailUiState(changes = ChangesUiState(files = dockFiles, canDiscard = true, discarding = true)),
        nowMs = NOW,
    )

    val background = ChatWorkUiState(rail = StatusRailUiState(backgroundCommands = backgroundCommands), nowMs = NOW)

    /** All three segments: 3 subagents (1 failed), 1 running command, 3 changed files with new ones. */
    val railAll = ChatWorkUiState(
        rail = StatusRailUiState(
            subagents = listOf(
                SubagentRowState("s-1", "Review the store", SubagentStatus.Running, detail = "Read chat.ts · 3 tools", elapsedMs = 8_000, canStop = true),
                SubagentRowState("s-2", "Review the host", SubagentStatus.Done, detail = "6 tools", elapsedMs = 41_000),
                SubagentRowState("s-3", "Check the docs", SubagentStatus.Failed, detail = "Rate limited", detailFailed = true, elapsedMs = 3_000),
            ),
            waitingBackground = 1,
            backgroundCommands = backgroundCommands.take(1),
            changes = ChangesUiState(files = dockFiles, hasNew = true),
        ),
        nowMs = NOW,
    )

    val planWithDetail = PlanUiState(
        planEntries.mapIndexed { i, entry ->
            if (i == 3) entry.copy(detail = "Cover the expired-token retry and the logout race; mock the refresh endpoint.") else entry
        },
        defaultCollapsed = false,
    )

    /** Content with an unknown block, for the expanded card's text result. */
    val searchCall = WorkToolCall(
        toolCallId = "q-refresh",
        title = "Search refresh(",
        kind = ToolKind.Search,
        status = ToolCallStatus.Completed,
        rawInput = input("pattern" to "refresh("),
        content = listOf(ToolCallContent.Content(ContentBlock.Text("src/auth/token-store.ts:3\nsrc/auth/session.ts:12\nsrc/api/client.ts:88"))),
        timestamp = NOW - 50_000,
        observedEndedAt = NOW - 49_700,
    )
}
