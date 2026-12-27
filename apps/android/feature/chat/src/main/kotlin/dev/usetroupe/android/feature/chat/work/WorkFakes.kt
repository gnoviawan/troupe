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
    /** The user stopped the last turn (v2 `C6`). */
    val stopped: Boolean = false,
)

/** The turn's activity group in a fake, with where its turn stands. */
fun WorkFake.activity(): Pair<TurnActivityItem, ParentTurn>? {
    val group = items.lastOrNull { it is TurnActivityItem } as? TurnActivityItem ?: return null
    return group to activityParentTurn(items, group)
}

/**
 * Work states for previews and screenshot tests, written from the mockup screens (`chat-working`,
 * `d-plan`, `d-subagents`, `d-background`, `d-failed-turn`, `d-long-turn`, `d-subagent-detail`).
 * Every transcript runs the real grouping pipeline.
 */
object WorkFakes {
    const val NOW = 1_766_140_000_000L
    const val AGENT = "Claude Code"
    const val CHAT_TITLE = "Fix the flaky login test"

    private fun turn(messages: List<WorkMessage>, tools: List<WorkToolCall>, active: Boolean): List<TurnTimelineItem> =
        groupTurnActivity(consolidateThoughtGroups(buildTimeline(messages, tools)), active)

    private fun input(vararg pairs: Pair<String, String>) = buildJsonObject {
        pairs.forEach { (k, v) -> put(k, JsonPrimitive(v)) }
    }

    private fun read(id: String, path: String, start: Long, end: Long, seq: Long) = WorkToolCall(
        toolCallId = id,
        title = "Read ${path.substringAfterLast('/')}",
        kind = ToolKind.Read,
        status = ToolCallStatus.Completed,
        rawInput = input("file_path" to path),
        locations = listOf(ToolCallLocation(path)),
        timestamp = start,
        observedEndedAt = end,
        seq = seq,
    )

    private fun command(id: String, command: String, start: Long, end: Long?, seq: Long, output: String, exit: Int?) = WorkToolCall(
        toolCallId = id,
        title = command,
        kind = ToolKind.Execute,
        status = when {
            end == null -> ToolCallStatus.InProgress
            exit == 0 -> ToolCallStatus.Completed
            else -> ToolCallStatus.Failed
        },
        rawInput = input("command" to command),
        terminalOutput = output,
        terminalExitCode = exit,
        timestamp = start,
        observedEndedAt = end,
        seq = seq,
    )

    // ---- chat-working: "Fix the flaky login test", 1m 12s in --------------------------------

    val loginPlan = listOf(
        PlanItem("Find why the login test is flaky", PlanStatus.Completed),
        PlanItem("Wait for the session cookie instead of a fixed sleep", PlanStatus.Completed),
        PlanItem("Run the login test 20 times in a row", PlanStatus.InProgress),
        PlanItem("Explain what changed and why", PlanStatus.Pending),
    )

    private val loginUser = WorkMessage.text(
        "u-login",
        MessageRole.User,
        "The login test fails one run in five. Can you find out why?",
        NOW - 73_000,
        1,
    )

    private val loginNarration = WorkMessage.text(
        "a-login",
        MessageRole.Agent,
        "The test waits for the redirect with a fixed 500 ms sleep. On a slow run the session cookie " +
            "lands later, so the assertion reads the old page.",
        NOW - 72_500,
        2,
    )

    private const val SPEC = "tests/e2e/login.spec.ts"
    private const val HELPER = "tests/e2e/helpers/wait-for-session.ts"

    private val readSpec = read("r-spec", SPEC, NOW - 72_000, NOW - 71_000, 3)

    val searchSleep = WorkToolCall(
        toolCallId = "q-sleep",
        title = "Search waitForTimeout",
        kind = ToolKind.Search,
        status = ToolCallStatus.Completed,
        rawInput = input("pattern" to "waitForTimeout"),
        content = listOf(ToolCallContent.Content(ContentBlock.Text("$SPEC:22\ntests/e2e/signup.spec.ts:31\ntests/e2e/checkout.spec.ts:41"))),
        timestamp = NOW - 70_000,
        observedEndedAt = NOW - 68_000,
        seq = 4,
    )

    private val specBefore = listOf(
        "import { test, expect } from '@playwright/test'",
        "",
        "test('signs in', async ({ page }) => {",
        "  await page.goto('/login')",
        "  await page.fill('#email', 'ada@example.com')",
        "  await page.click('button[type=submit]')",
        "  await page.waitForTimeout(500)",
        "  await expect(page).toHaveURL('/dashboard')",
        "})",
    )

    private val specAfter = specBefore.take(6) + listOf(
        "  // Wait for the session cookie, not a fixed time.",
        "  await waitForSession(page, {",
        "    cookie: 'session',",
        "    timeout: 10_000,",
        "  })",
        "  const cookies = await page.context().cookies()",
        "  expect(cookies.some((c) => c.name === 'session')).toBe(true)",
        "  await page.waitForURL('/dashboard')",
        "  await expect(page.getByRole('heading')).toHaveText('Dashboard')",
        "  await page.waitForLoadState('networkidle')",
        "  await expect(page.getByText('Signed in')).toBeVisible()",
        "  await page.screenshot({ path: 'signed-in.png' })",
    ) + specBefore.drop(7)

    val editSpec = WorkToolCall(
        toolCallId = "e-spec",
        title = "Edit login.spec.ts",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        content = listOf(ToolCallContent.Diff(SPEC, specBefore.joinToString("\n"), specAfter.joinToString("\n"))),
        locations = listOf(ToolCallLocation(SPEC, 7)),
        timestamp = NOW - 62_000,
        observedEndedAt = NOW - 61_000,
        seq = 5,
    )

    val createHelper = WorkToolCall(
        toolCallId = "e-helper",
        title = "Write wait-for-session.ts",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        content = listOf(ToolCallContent.Diff(HELPER, null, "export const waitForSession = (page, o) => page.waitForFunction(() => document.cookie.includes(o.cookie), o)")),
        locations = listOf(ToolCallLocation(HELPER)),
        timestamp = NOW - 58_000,
        observedEndedAt = NOW - 57_500,
        seq = 6,
    )

    private val runLogin = command("x-login", "bun test login", NOW - 48_000, null, 7, "Running tests 3/4", null)

    val loginFiles = listOf(
        ChangedFile(SPEC, "tests/e2e", added = 12, removed = 1, status = ChangedFileStatus.Modified, unseen = true),
        ChangedFile(HELPER, "tests/e2e/helpers", added = 1, status = ChangedFileStatus.Added, unseen = true),
    )

    private val finder = SubagentRowState(
        "s-sleep",
        "Find other tests that sleep",
        SubagentStatus.Running,
        detail = "Reading signup.spec.ts",
        elapsedMs = 32_000,
        canStop = true,
    )

    private val working = ChatWorkUiState(
        plan = loginPlan,
        status = StripStatus.Working("Running tests", sinceMs = NOW - 48_000),
        subagents = listOf(finder),
        changes = ChangesUiState(files = loginFiles),
        agentName = AGENT,
        nowMs = NOW,
    )

    val chatWorking = WorkFake(
        state = working,
        items = turn(listOf(loginUser, loginNarration), listOf(readSpec, searchSleep, editSpec, createHelper, runLogin), active = true),
    )

    /** v2 `C1`: the live turn with no plan, so only the strip docks above the composer. */
    val liveTurn = chatWorking.copy(state = working.copy(plan = emptyList()))

    /** A long live turn: thoughts and commands take turns between two messages, then again up to now. */
    val interleavedTurn: WorkFake = run {
        val start = NOW - 60_000
        val user = WorkMessage.text("u-gpu", MessageRole.User, "Can the renderer use the GPU?", start, 1)
        fun thought(seq: Long) = WorkMessage.text("t-gpu-$seq", MessageRole.Thought, "Look at step $seq next.", start + seq * 1_000, seq)
        fun ran(seq: Long, live: Boolean = false) =
            command("x-gpu-$seq", "sed -n ${seq}0,${seq}9p gl/far.c", start + seq * 1_000, if (live) null else start + seq * 1_000 + 900, seq, "", if (live) null else 0)
        val note = WorkMessage.text("a-gpu", MessageRole.Agent, "The design is getting clear. First I read the parts that have to connect: webgl.js, render and draw.", start + 20_000, 20)
        val messages = listOf(user, thought(2), thought(7), thought(12), note, thought(21), thought(26))
        val calls = (3L..6L).map { ran(it) } + (8L..11L).map { ran(it) } + (22L..25L).map { ran(it) } +
            editSpec.copy(toolCallId = "e-gpu", timestamp = start + 27_000, observedEndedAt = start + 27_500, seq = 27) + ran(28, live = true)
        WorkFake(state = working.copy(plan = emptyList(), subagents = emptyList()), items = turn(messages, calls, active = true))
    }

    /** v2 `C2`: a thought and a command that ran, both openable. */
    val thoughtAndOutput: WorkFake = run {
        val user = WorkMessage.text("u-ci", MessageRole.User, "Why does it only fail on CI?", NOW - 30_000, 1)
        val thought = WorkMessage.text(
            "t-ci",
            MessageRole.Thought,
            "CI runs headless at 1280x720, so the viewport is shorter than my laptop. The footer is fixed, so on the short " +
                "viewport it sits on top of the submit button. Locally the window is taller and the overlap never happens.",
            NOW - 29_000,
            2,
        )
        val ran = command(
            "x-ci",
            "bun test visual --ci",
            NOW - 22_000,
            NOW - 10_000,
            3,
            "\$ bun test visual --ci\n ✓ home renders          (1.2s)\n ✗ login fits viewport   (0.8s)\n   expected footer.top ≥ 720\n   received 642",
            0,
        )
        val next = command("x-ci-2", "bun test visual", NOW - 4_000, null, 4, "", null)
        WorkFake(
            state = working.copy(plan = emptyList(), status = StripStatus.Working("Thinking", sinceMs = NOW - 4_000), subagents = emptyList()),
            items = turn(listOf(user, thought), listOf(ran, next), active = true),
        )
    }

    /** v2 `C6`: the user stopped the turn while the tests ran. */
    val stoppedTurn = WorkFake(
        state = working.copy(plan = emptyList(), status = StripStatus.Idle, subagents = emptyList()),
        items = turn(listOf(loginUser, loginNarration), listOf(readSpec, searchSleep, editSpec, createHelper, runLogin), active = false),
        stopped = true,
    )

    /** v2 `F1`: git's uncommitted files from this chat, discard allowed. */
    val gitChanges = working.copy(
        plan = emptyList(),
        status = StripStatus.Idle,
        subagents = listOf(
            SubagentRowState("s-auth", "Audit auth pages", SubagentStatus.Done, detail = "4 files", elapsedMs = 100_000),
            SubagentRowState("s-settings", "Audit settings pages", SubagentStatus.Done, detail = "Done", elapsedMs = 52_000),
        ),
        changes = ChangesUiState(
            files = listOf(
                ChangedFile("src/styles/layout.css", "src/styles", 3, 2, ChangedFileStatus.Modified),
                ChangedFile("src/styles/login.css", "src/styles", 12, 1, ChangedFileStatus.Modified),
                ChangedFile(HELPER, "tests/helpers", 1, 0, ChangedFileStatus.Untracked),
            ),
            source = ChangesSource.Git,
            canDiscard = true,
        ),
    )

    /** v2 `F5`: a dev server still running, one passed and one failed run. */
    val backgroundV2 = gitChanges.copy(
        background = listOf(
            BackgroundRow(BackgroundCommand("b-dev", "Dev server", "bun run dev", NOW - 4 * 60_000, BackgroundCommandState.Running), output = "\$ vite\n✓ Ready on http://localhost:5173"),
            BackgroundRow(BackgroundCommand("b-visual", "Visual tests", "bun test visual", NOW - 120_000, BackgroundCommandState.Ended, NOW - 82_000), exitCode = 0),
            BackgroundRow(
                BackgroundCommand("b-lint", "Lint", "bun run lint", NOW - 60_000, BackgroundCommandState.Ended, NOW - 54_000),
                output = "\$ eslint src\nsrc/styles/login.css\n  1:1  error  Unexpected empty block\n✖ 1 problem",
                exitCode = 1,
            ),
        ),
    )

    // ---- d-subagents: one running, two done ----------------------------------------------

    val subagentsSheet = working.copy(
        subagents = listOf(
            finder,
            SubagentRowState("s-ci", "Check CI history for the flake", SubagentStatus.Done, detail = "Failed 6 of 30 runs", elapsedMs = 65_000),
            SubagentRowState("s-cookie", "Read how the cookie is set", SubagentStatus.Done, detail = "Set after the redirect", elapsedMs = 41_000),
        ),
    )

    // ---- d-background: a dev server and a finished test run --------------------------------

    val backgroundCommands = listOf(
        BackgroundCommand("x-dev", "Dev server", "bun run dev", NOW - 12 * 60_000, BackgroundCommandState.Running),
        BackgroundCommand("x-auth", "Auth tests", "bun test src/auth", NOW - 3 * 60_000 - 2_310, BackgroundCommandState.Ended, NOW - 3 * 60_000),
    )

    val backgroundSheet = working.copy(
        background = listOf(
            BackgroundRow(
                backgroundCommands[0],
                output = "\$ vite\n✓ Ready on http://localhost:5173\nGET /login 200 in 18 ms\nGET /dashboard 200 in 41 ms",
            ),
            BackgroundRow(
                backgroundCommands[1],
                output = "bun test v1.3.4\n✓ session.test.ts (9)\n✓ cookie.test.ts (5)\n14 pass · 0 fail · exit 0 [2.31s]",
                exitCode = 0,
            ),
        ),
    )

    // ---- d-failed-turn: lint fails after the edit -----------------------------------------

    val failedLint = command(
        "x-lint",
        "bun run lint",
        NOW - 45_000,
        NOW - 42_000,
        6,
        "\$ eslint tests\n$HELPER\n  1:14  error  Missing return type on function\n\n✖ 1 problem (1 error, 0 warnings)\nerror: script \"lint\" exited with code 1",
        1,
    )

    private val failedReply = WorkMessage.text(
        "a-lint",
        MessageRole.Agent,
        "Lint failed after my edit, so I stopped before running the tests.",
        NOW - 40_000,
        7,
    )

    val failedTurn = WorkFake(
        state = working.copy(
            plan = loginPlan.mapIndexed { i, e -> if (i == 1) e.copy(status = PlanStatus.InProgress) else if (i > 1) e.copy(status = PlanStatus.Pending) else e },
            status = StripStatus.Failed("bun run lint failed"),
            subagents = emptyList(),
        ),
        items = turn(
            listOf(loginUser.copy(timestamp = NOW - 140_000), failedReply),
            listOf(
                readSpec.copy(timestamp = NOW - 139_000, observedEndedAt = NOW - 138_000),
                editSpec.copy(seq = 4),
                createHelper.copy(seq = 5),
                failedLint,
            ),
            active = false,
        ).map { if (it is TurnActivityItem) it.copy(durationMs = 100_000) else it },
    )

    // ---- d-long-turn: a folded earlier turn, then 4m 10s of work summed up -------------------

    private const val LONG_START = NOW - 260_000

    private val earlierTurn: Pair<List<WorkMessage>, List<WorkToolCall>> = run {
        val user = WorkMessage.text("u-where", MessageRole.User, "Where does the theme live?", LONG_START - 60_000, 1)
        val reads = (1..6).map { i -> read("r-theme-$i", "src/theme/part$i.ts", LONG_START - 58_000 + i * 5_000L, LONG_START - 57_000 + i * 5_000L, 1L + i) }
        val reply = WorkMessage.text("a-where", MessageRole.Agent, "The theme lives in src/theme, and the settings page reads it from theme-store.ts.", LONG_START - 22_000, 8)
        listOf(user, reply) to reads
    }

    private val folders = listOf("src/settings", "src/theme", "src/app", "src/lib", "src/hooks", "src/styles", "tests/unit")

    private fun restoredEdit(id: String, path: String, added: Int, removed: Int, start: Long, seq: Long) = WorkToolCall(
        toolCallId = id,
        title = "Edit ${path.substringAfterLast('/')}",
        kind = ToolKind.Edit,
        status = ToolCallStatus.Completed,
        rawInput = input("file_path" to path),
        locations = listOf(ToolCallLocation(path)),
        diffStat = LineStat(added, removed),
        timestamp = start,
        observedEndedAt = start + 1_000,
        seq = seq,
    )

    val longTurn: WorkFake = run {
        val user = WorkMessage.text(
            "u-dark",
            MessageRole.User,
            "Add a dark mode switch to the settings page, and keep the choice after a reload.",
            LONG_START,
            20,
        )
        val thought = WorkMessage.text(
            "t-dark",
            MessageRole.Thought,
            "The theme store already has a **mode** field. Read the settings page and the store first.",
            LONG_START + 1_000,
            21,
        )
        // Reads 0:09 to 1:57, edits 1:58 to 3:31, commands 3:32 to 4:13.
        val reads = (0 until 44).map { i ->
            val start = LONG_START + 9_000 + i * 2_500L
            read("r-dark-$i", "${folders[i % folders.size]}/file$i.ts", start, start + 1_000, 22L + i)
        }
        val editsStart = LONG_START + 118_000
        val edits = listOf(
            restoredEdit("e-page", "src/settings/settings-page.tsx", 49, 9, editsStart, 70),
            restoredEdit("e-store", "src/theme/theme-store.ts", 34, 3, editsStart + 46_000, 71),
            restoredEdit("e-css", "src/settings/settings.css", 3, 0, editsStart + 92_000, 72),
        )
        val commandsStart = LONG_START + 212_000
        val commands = listOf(
            command("x-tsc", "bun x tsc --noEmit", commandsStart, commandsStart + 24_000, 73, "", 0),
            command("x-lint-ok", "bun run lint", commandsStart + 25_000, commandsStart + 41_000, 74, "", 0),
        )
        val reply = WorkMessage.text(
            "a-dark",
            MessageRole.Agent,
            "Settings now has a Dark mode switch. The choice is saved, so a reload keeps it. I haven't run the tests yet.",
            LONG_START + 250_000,
            80,
        )
        val (earlierMessages, earlierReads) = earlierTurn
        val items = turn(earlierMessages + listOf(user, thought, reply), earlierReads + reads + edits + commands, active = false)
        val activities = items.filterIsInstance<TurnActivityItem>()
        WorkFake(
            state = ChatWorkUiState(
                changes = ChangesUiState(
                    files = listOf(
                        ChangedFile("src/settings/settings-page.tsx", "src/settings", 49, 9, ChangedFileStatus.Modified),
                        ChangedFile("src/theme/theme-store.ts", "src/theme", 34, 3, ChangedFileStatus.Modified),
                        ChangedFile("src/settings/settings.css", "src/settings", 3, 0, ChangedFileStatus.Modified),
                    ),
                ),
                agentName = AGENT,
                nowMs = NOW,
            ),
            items = items.map { item ->
                when (item) {
                    activities.first() -> (item as TurnActivityItem).copy(durationMs = 38_000)
                    activities.last() -> (item as TurnActivityItem).copy(durationMs = 250_000)
                    else -> item
                }
            },
        )
    }

    // ---- d-subagent-detail: the finder as a chat of its own ---------------------------------

    val subagentDetail: WorkFake = run {
        val start = NOW - 32_000
        val prompt = WorkMessage.text(
            "u-finder",
            MessageRole.User,
            "Search tests/ for other tests that use waitForTimeout or a fixed sleep. List each file and line, " +
                "and say if it waits for a redirect. Don't edit anything.",
            start,
            1,
        )
        val search = searchSleep.copy(
            toolCallId = "q-finder",
            content = listOf(ToolCallContent.Content(ContentBlock.Text((1..7).joinToString("\n") { "tests/e2e/spec$it.ts:$it" }))),
            timestamp = start + 1_000,
            observedEndedAt = start + 3_000,
            seq = 2,
        )
        val calls = listOf(
            search,
            read("r-checkout", "tests/e2e/checkout.spec.ts", start + 4_000, start + 5_000, 3),
            read("r-profile", "tests/e2e/profile.spec.ts", start + 6_000, start + 7_000, 4),
            read("r-signup", "tests/e2e/signup.spec.ts", NOW - 4_000, NOW - 4_000, 6).copy(status = ToolCallStatus.InProgress, observedEndedAt = null),
        )
        val note = WorkMessage.text(
            "a-finder",
            MessageRole.Agent,
            "So far 2 of 7 hits wait for a redirect: checkout.spec.ts:41 and profile.spec.ts:18. The rest sleep before an animation.",
            start + 8_000,
            5,
            streaming = false,
        )
        WorkFake(
            state = ChatWorkUiState(
                status = StripStatus.Working("Reading signup.spec.ts", sinceMs = NOW - 4_000),
                parent = CHAT_TITLE,
                agentName = AGENT,
                nowMs = NOW,
            ),
            items = turn(listOf(prompt, note), calls, active = true),
        )
    }

    // ---- Empty sheet tabs -----------------------------------------------------------------

    val emptyWork = ChatWorkUiState(status = StripStatus.Working("Thinking", sinceMs = NOW - 3_000), agentName = AGENT, nowMs = NOW)

    // ---- Single cards ---------------------------------------------------------------------

    val commandDone = command(
        "x-tests",
        "bun test src/auth",
        NOW - 66_000,
        NOW - 63_600,
        3,
        "bun test v1.3.4\n\nsrc/auth/session.test.ts:\n✓ logs in [4.12ms]\n✓ refreshes an expired token [1.88ms]\n✓ clears on logout [0.41ms]\n\n 3 pass\n 0 fail\nRan 3 tests across 1 file. [182.00ms]",
        0,
    )

    val runningCommand = command(
        "x-dev",
        "bun run dev",
        NOW - 75_000,
        null,
        3,
        "\$ vite\n  VITE v6.0.3  ready in 412 ms\n  ➜  Local:   http://localhost:5173/",
        null,
    )

    val readCall = readSpec
    val editCall = editSpec
    val createCall = createHelper
    val failedCommand = failedLint
    val searchCall = searchSleep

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

    /** Two subagents launched together, for the transcript's subagent group. */
    val reviewers: List<WorkToolCall> = listOf("Review the store" to "Read chat.ts · 3 tools", "Review the host" to "Read client.rs · 2 tools")
        .mapIndexed { i, (title, detail) ->
            WorkToolCall(
                toolCallId = "s-review-$i",
                title = title,
                kind = ToolKind.Other,
                status = ToolCallStatus.InProgress,
                timestamp = NOW - 10_000,
                seq = 3L + i,
                subagent = SubagentInfo(title = title, activity = SubagentActivity.Running, canStop = true, startedAt = NOW - 10_000, detail = detail),
            )
        }
}
