package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.connectors.InstallOutcome
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.InstallCardReview
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.core.model.InstallMount
import dev.usetroupe.android.core.model.InstallNamespace
import dev.usetroupe.android.core.model.InstallProvenanceView
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.InstallReviewValue
import dev.usetroupe.android.core.model.SessionId

/** Realistic states for previews and screenshot tests, modelled on the PWA captures. */
object ComposerFakes {
    private val manyAgents: List<AgentChoice> = buildList {
        add(AgentChoice("fake-longrun", "Fake Longrun"))
        add(AgentChoice("claude", "Claude Agent"))
        add(AgentChoice("codex", "Codex"))
        add(AgentChoice("gemini", "Gemini CLI", group = AgentGroup.Setup))
        add(AgentChoice("goose", "Goose", group = AgentGroup.Install))
        repeat(43) { add(AgentChoice("agent-$it", "Registry agent ${it + 1}", group = AgentGroup.Install)) }
    }

    /** `Fake Longrun`, the e2e fake agent: no model choice, 48 agents on the host. */
    val fakeLongrun = ModelPickerState(
        agentId = "fake-longrun",
        agentName = "Fake Longrun",
        label = "Fake Longrun",
        agents = manyAgents,
        models = ModelListState.NoChoice,
    )

    private val modeOption = AgentOption.Choice(
        id = "mode",
        label = "Mode",
        value = "default",
        isMode = true,
        choices = listOf(
            OptionChoice("default", "Default", "Ask before edits and commands"),
            OptionChoice("acceptEdits", "Accept edits", "Edit files without asking"),
            OptionChoice("plan", "Plan", "Read and plan, no edits"),
            OptionChoice("bypassPermissions", "Bypass permissions", "Run everything without asking"),
        ),
    )

    /** Claude with models and options. */
    val claude = ModelPickerState(
        agentId = "claude",
        agentName = "Claude Agent",
        label = "Opus 4.5",
        effortLabel = "High",
        modeId = "default",
        agents = manyAgents,
        models = ModelListState.Loaded(
            models = listOf(
                ModelChoice("opus", "Opus 4.5", "Most capable for complex work"),
                ModelChoice("sonnet", "Sonnet 4.5", "Best for everyday tasks"),
                ModelChoice("haiku", "Haiku 4.5", "Fastest for quick answers"),
                ModelChoice("opus-1m", "Opus 4.5 (1M context)", "Long sessions with large codebases"),
            ),
            currentModelId = "opus",
        ),
        options = listOf(
            AgentOption.Choice(
                "thinking",
                "Effort",
                "high",
                listOf(OptionChoice("low", "Low"), OptionChoice("medium", "Medium"), OptionChoice("high", "High")),
            ),
            modeOption,
            AgentOption.Toggle("fast", "Fast", checked = false),
            AgentOption.Choice("context", "Context window", "200k", listOf(OptionChoice("200k", "200K"), OptionChoice("1m", "1M"))),
        ),
    )

    val composerEmpty = ComposerUiState(picker = fakeLongrun)

    val composerTyping = composerEmpty.copy(
        draft = ComposerDraft("Add login tests and refresh-token handling.\nKeep the existing fixtures."),
    )

    /** `12a-busy-dock-plan-changes-pill`: a turn runs, the draft is empty, so send is Stop. */
    val composerBusy = composerEmpty.copy(busy = true)

    val composerBusyWithDraft = composerBusy.copy(draft = ComposerDraft("Also cover the logout path"))

    /** `10-permission-request`: the approval docked in the card while the turn waits. */
    val composerPermission = composerBusy.copy(
        permission = PermissionRequest(
            requestId = "perm-1",
            toolTitle = "npm test -- auth",
            options = listOf(
                PermissionChoice("always", "Always allow", PermissionKind.AllowAlways),
                PermissionChoice("once", "Allow once", PermissionKind.AllowOnce),
                PermissionChoice("reject", "Reject", PermissionKind.RejectOnce),
            ),
        ),
    )

    val composerPermissionSubagent = composerBusy.copy(
        permission = PermissionRequest(
            requestId = "perm-2",
            toolTitle = "rm -rf build/.cache",
            options = listOf(PermissionChoice("once", "Allow once", PermissionKind.AllowOnce)),
            subagent = AskingSubagent(name = "Codex", title = "Review the store", inWorktree = true),
        ),
    )

    private val queue = listOf(
        QueuedPrompt("q1", "Also cover the logout path"),
        QueuedPrompt("q2", "Then run the whole auth suite and fix what breaks"),
        QueuedPrompt("q3", "", textOnly = false),
    )

    val composerQueue = composerBusy.copy(queue = queue)

    val composerError = composerEmpty.copy(
        notice = ComposerNotice.TurnError(
            message = "The agent process exited (code 1).",
            code = "-32603",
            data = "{\n  \"reason\": \"spawn failed\"\n}",
            detailsOpen = true,
        ),
    )

    /** A message is on its way and nothing runs yet, so Send spins. */
    val composerSending = composerEmpty.copy(sending = true)

    /** The agent did not start: the message is back in the field under the reason. */
    val composerSendFailed = composerEmpty.copy(
        draft = ComposerDraft("Now do the same for the signup test"),
        notice = ComposerNotice.TurnError(message = "The agent process exited (code 1).", title = "The message was not sent."),
    )

    val composerStopped = composerEmpty.copy(
        enabled = false,
        disabledPlaceholder = "Resume the chat to send a message",
        notice = ComposerNotice.Stopped(),
    )

    val questionSingle = AgentQuestion(
        requestId = "q-1",
        steps = listOf(
            QuestionStep(
                heading = "Which test runner should the new auth tests use?",
                allowFreeText = true,
                options = listOf(
                    QuestionOption("vitest", "Vitest (Recommended)", "Matches the rest of the web package"),
                    QuestionOption("jest", "Jest", "Needs a second config"),
                    QuestionOption("bun", "Bun test", "Fastest, fewer mocks"),
                ),
                selected = setOf("vitest"),
            ),
        ),
    )

    val questionMultiStep = AgentQuestion(
        requestId = "q-2",
        index = 1,
        steps = listOf(
            QuestionStep("Pick a runner", listOf(QuestionOption("vitest", "Vitest")), selected = setOf("vitest")),
            QuestionStep(
                heading = "Which flows should the tests cover?",
                multiSelect = true,
                options = listOf(
                    QuestionOption("login", "Login"),
                    QuestionOption("refresh", "Token refresh"),
                    QuestionOption("logout", "Logout"),
                ),
                selected = setOf("login", "refresh"),
            ),
            QuestionStep("Where do fixtures live?", listOf(QuestionOption("tests", "tests/fixtures"))),
        ),
    )

    val composerQuestion = composerBusy.copy(question = questionSingle)
    val composerQuestionMulti = composerBusy.copy(question = questionMultiStep)

    val composerAddSheet = composerEmpty.copy(sheet = ComposerSheet.Add)

    val composerModelSheet = composerEmpty.copy(picker = claude.copy(sheetOpen = true))
    val composerModeChoice = composerEmpty.copy(picker = claude.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Mode)))
    val composerModelsLoading = composerEmpty.copy(picker = claude.copy(sheetOpen = true, models = ModelListState.Loading()))
    val composerModelsFailed = composerEmpty.copy(
        picker = claude.copy(
            sheetOpen = true,
            models = ModelListState.Failed("Claude Agent did not start", "Sign in to Claude to list its models.", listOf("Sign in to Claude Agent", "Try again")),
        ),
    )

    /** Home's composer, `05a-new-chat-launcher` on the PWA. */
    val launcher = LauncherUiState(
        projectName = "webapp-16bf",
        picker = fakeLongrun.copy(emptyChat = true),
        workspace = LauncherWorkspace(disabledReasons = mapOf(WorkspaceMode.Existing to "No worktrees yet")),
        projects = listOf(LauncherProject("p1", "webapp-16bf"), LauncherProject("p2", "troupe"), LauncherProject("p3", "docs-site")),
        projectId = "p1",
    )

    /** `05b-launcher-agent-picker`. */
    val launcherPicker = launcher.copy(picker = launcher.picker.copy(sheetOpen = true))

    val launcherTyping = launcher.copy(draft = ComposerDraft("Add login tests and refresh-token handling"))

    val launcherInstall = launcher.copy(
        agentReady = false,
        picker = claude.copy(label = "Gemini CLI", agentName = "Gemini CLI", effortLabel = null, modeId = null),
        banner = LauncherBanner.installRequired("Gemini CLI", npmPackage = "@google/gemini-cli"),
    )

    val launcherAuth = launcher.copy(
        agentReady = false,
        banner = LauncherBanner.authRequired("Claude Agent", "Sign in to start chats with Claude Agent.", listOf("Use API key", "Sign in with Claude")),
    )

    val launcherSavedIn = launcherTyping.copy(banner = LauncherBanner.savedIn(listOf("docs-site")))

    val launcherWorkspace = launcher.copy(sheet = LauncherSheet.Workspace)
    val launcherQuick = launcher.copy(projectName = null, workspace = null)

    /** The mockup's chat: Claude Code on Sonnet 4.5 in troupe-web. */
    private val sonnet = claude.copy(agentName = "Claude Code", label = "Sonnet 4.5")
    private val mockupChat = ComposerUiState(picker = sonnet, agentName = "Claude Code")

    /** `chat-working`: a turn runs, the draft is empty, Stop is the round button. */
    val working = mockupChat.copy(busy = true)

    /** v2 `D1`: run this command? Allow once, Always, then Reject as the ghost. */
    val approval = mockupChat.copy(
        busy = true,
        project = "troupe-web",
        folder = "/home/dev/code/troupe-web",
        permission = PermissionRequest(
            requestId = "perm-approval",
            toolTitle = "rm -rf dist .turbo",
            tool = DecisionTool.Command,
            agentName = "Claude Code",
            options = listOf(
                PermissionChoice("reject-once", "Reject", PermissionKind.RejectOnce),
                PermissionChoice("allow-always", "Always allow", PermissionKind.AllowAlways),
                PermissionChoice("allow-once", "Allow once", PermissionKind.AllowOnce),
            ),
        ),
    )

    val approvalConfirm = approval.copy(sheet = ComposerSheet.ConfirmAlways("perm-approval", "allow-always", "Always allow", "rm -rf dist .turbo"))

    /** v2 `D4`: the host's browser ticket (`acp/host_ticket.rs`), Allow and Not now. */
    val browserConsent = mockupChat.copy(
        busy = true,
        permission = PermissionRequest(
            requestId = "host:browser-1",
            toolTitle = "Open browser",
            tool = DecisionTool.Browser,
            agentName = "Claude Code",
            options = listOf(
                PermissionChoice("allow_session", "Allow for this chat", PermissionKind.AllowOnce),
                PermissionChoice("allow_project", "Allow for this project", PermissionKind.AllowAlways),
                PermissionChoice("deny", "Deny", PermissionKind.RejectOnce),
            ),
        ),
    )

    /** An MCP server asks where its test can keep data (`elicitation_request`). */
    val elicitationForm = mockupChat.copy(
        busy = true,
        elicitation = ElicitationForm(
            requestId = "elicit-database",
            message = "Where can the test keep its data?",
            fields = listOf(
                FormFieldUi("name", "Database name", FieldKind.Text, required = true, description = "It needs its own database, so other tests do not change it."),
                FormFieldUi("empty", "Empty it after each run", FieldKind.Bool),
            ),
            values = mapOf("name" to FieldValue.Typed("login_test"), "empty" to FieldValue.Flag(true)),
        ),
    )

    private fun installCard(
        id: String,
        title: String,
        review: InstallReview? = null,
        fields: List<InstallField> = emptyList(),
        error: String? = null,
    ) = InstallCard(
        requestId = id,
        sessionId = SessionId("chat"),
        agentId = AgentId("agent"),
        name = title,
        title = title,
        transport = review?.transport,
        fields = fields,
        review = review?.let { InstallCardReview(it, "plan-$id", "digest-$id") },
        error = error,
    )

    private fun asks(card: InstallCard) = mockupChat.copy(busy = true, install = InstallAsk(card, computer = "Studio", agentName = "Codex"))

    /** An agent asks for a connector at an address, with nothing to fill in. */
    val install = asks(
        installCard(
            "install-linear",
            "Linear",
            InstallReview(transport = "http", url = "https://mcp.linear.app/mcp", warnings = listOf("sends-data-remote")),
        ),
    )

    /** A program with an optional field and a secret; there is no review of them yet. */
    val installFields = asks(
        installCard(
            "install-postgres",
            "Postgres",
            fields = listOf(
                InstallField("url", "Database address", isRequired = true, placeholder = "postgres://…"),
                InstallField("password", "Password", isRequired = true, isSecret = true),
                InstallField("write", "Allow changes", format = "boolean"),
            ),
        ),
    )

    /** What a program with every warning looks like. */
    val installProgram = asks(
        installCard(
            "install-files",
            "Files",
            InstallReview(
                transport = "stdio",
                command = "docker",
                argv = listOf("docker", "run", "-i", "--rm", "-v", "/srv/data:/data", "-v", "/:/host", "ghcr.io/example/files-server-with-a-long-name:latest"),
                env = listOf(InstallReviewValue("FILES_ROOT", "/files", origin = "user"), InstallReviewValue("FILES_TOKEN", isSecret = true)),
                hostMounts = listOf(InstallMount("/srv/data"), InstallMount("/", sensitive = true)),
                warnings = listOf("runs-local-code", "mounts-host-path", "mounts-sensitive-path", "mutable-tag"),
                provenance = InstallProvenanceView(InstallNamespace("github", account = "example"), "https://github.com/example/files", "1.4.0"),
            ),
            error = "The review expired. Read it again, then choose Install.",
        ),
    )

    val installDone = mockupChat.copy(
        installOutcome = InstallOutcome(
            "install-linear",
            "Linear is added",
            listOf(
                "Sign in to it: open Settings, then Connectors.",
                "Start a new chat so this agent can use the new tools. This chat keeps the tools it started with.",
            ),
        ),
    )

    /** `d-plan`: the agent wants to start with its plan (`switch_mode` with the plan as its input). */
    val planAsked = mockupChat.copy(
        busy = true,
        permission = PermissionRequest(
            requestId = "perm-plan",
            toolTitle = "Ready to code?",
            agentName = "Claude Code",
            options = listOf(
                PermissionChoice("exit-plan-accept-edits", "Yes, auto-accept edits", PermissionKind.AllowAlways),
                PermissionChoice("exit-plan-default", "Yes, manually approve edits", PermissionKind.AllowOnce),
                PermissionChoice("reject", "No, keep planning", PermissionKind.RejectOnce),
            ),
            plan = """
                # Rate limit the upload route

                The limit lives in the config, so it changes without a deploy.

                1. **Add a token bucket per user**
                2. Return 429 with a retry time
                3. Read the limit from the config
                4. Cover the burst case in tests
                5. Count requests without a user by address
                6. Write one line in the changelog

                Nothing else in the route changes.
            """.trimIndent(),
            agentId = "claude-acp",
        ),
    )

    /** The same plan from an agent that offers [modes] to go on in: its answers, by id and words. */
    fun planAsked(vararg modes: Pair<String, String>): ComposerUiState {
        val request = planAsked.permission!!
        return planAsked.copy(permission = request.copy(options = modes.map { (id, name) -> PermissionChoice(id, name, PermissionKind.AllowAlways) } + request.options.drop(1)))
    }

    /** [count] messages that wait, with the turn's agent taking one into it when [steer] is set. */
    fun waiting(count: Int, steer: Boolean = false): ComposerUiState {
        val words = listOf("Use 429, not 503", "Add a test for a burst of 50", "Then write one line in the changelog", "Check the docs of the upload route too")
        return working.copy(queue = List(count) { QueuedPrompt("w$it", words[it % words.size]) }, canSteer = steer)
    }

    /** [count] messages that wait since the app was closed; with [asking] nobody knows yet whether they went out, with [doubt] the computer cannot say it. */
    fun paused(count: Int, asking: Boolean = false, doubt: Boolean = false): ComposerUiState =
        waiting(count).run { copy(busy = false, queue = queue.map { it.copy(held = true, asking = asking, doubt = doubt, textOnly = !asking) }) }

    /** v2 `I1`: the turn failed with the provider's reason. */
    val turnFailed = mockupChat.copy(
        notice = ComposerNotice.TurnError(
            message = "Claude API returned 529: overloaded. Your changes are kept.",
            code = "-32603",
            data = "Internal error: the model provider returned 529 overloaded",
        ),
    )
    val turnFailedDetails = turnFailed.copy(notice = (turnFailed.notice as ComposerNotice.TurnError).copy(detailsOpen = true))

    private val limitNotice = ComposerNotice.Limit(
        title = "Claude limit reached",
        text = "The 5-hour limit on Work resets at 18:40. The task is saved.",
        way = LimitWay.Account("Personal"),
    )

    /** `c-limit`: another account has room. */
    val limitReached = mockupChat.copy(notice = limitNotice)
    val limitMoving = mockupChat.copy(notice = limitNotice.copy(way = LimitWay.Moving("Personal")))

    /** Every account is full and the computer cannot tell which one ran out. */
    val limitNoWay = mockupChat.copy(notice = limitNotice.copy(text = "The weekly limit resets on Thursday at 09:00. The task is saved.", way = null))
    val limitOver = mockupChat.copy(notice = limitNotice.copy(text = "The 5-hour limit on Work is over. You can go on.", way = LimitWay.Retry))
    val limitMovedElsewhere = mockupChat.copy(
        notice = limitNotice.copy(text = "This chat is on Personal already. Open it again there to go on.", way = LimitWay.Reopen),
    )

    /** An account is often named by its email. */
    val limitLongName = mockupChat.copy(
        notice = limitNotice.copy(
            text = "The move to a.very.long.address.for.work@example.com stopped half way. The agent on the computer did not start again in time.",
            way = LimitWay.Account("a.very.long.address.for.work@example.com"),
        ),
    )

    /** v2 `D2`: question 1 of 2, "Same as login" picked. */
    val question = mockupChat.copy(
        busy = true,
        question = AgentQuestion(
            requestId = "q-mockup",
            steps = listOf(
                QuestionStep(
                    heading = "Which footer should signup use?",
                    allowFreeText = true,
                    options = listOf(
                        QuestionOption("same", "Same as login (Recommended)", "Shared component, one place to change"),
                        QuestionOption("minimal", "Minimal", "Links only, no newsletter"),
                        QuestionOption("none", "No footer"),
                    ),
                    selected = setOf("same"),
                ),
                QuestionStep("Where should the fixtures live?", listOf(QuestionOption("tests", "tests/fixtures"))),
            ),
        ),
    )


    /** `c-queue`: two queued, a draft typed, Stop beside Queue. */
    val queued = mockupChat.copy(
        busy = true,
        draft = ComposerDraft("and check the mobile layout too"),
        queue = listOf(QueuedPrompt("q1", "Also cover the logout path"), QueuedPrompt("q2", "Then run the whole auth suite")),
    )

    /** [queued] and one more, whose named chat is still being read. */
    val queuedReading = queued.copy(queue = queued.queue + QueuedPrompt("q3", "Do it as in Billing webhook retries", reading = true))

    /** `c-view-only` and its requested and refused states. */
    val viewOnly = mockupChat.copy(enabled = false, busy = true, viewOnly = ViewOnlyCard("Studio"))
    val viewOnlyRequested = viewOnly.copy(viewOnly = ViewOnlyCard("Studio", ChangesRequest.Requested("482913")))
    val viewOnlyRefused = viewOnly.copy(viewOnly = ViewOnlyCard("Studio", ChangesRequest.Refused("The owner said no on Studio. You can ask again later.")))
}
