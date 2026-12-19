package dev.usetroupe.android.feature.chat.composer

/** Realistic states for previews and screenshot tests, modelled on the PWA captures. */
object ComposerFakes {
    private val manyAgents: List<AgentChoice> = buildList {
        add(AgentChoice("fake-longrun", "Fake Longrun", modelCount = 0))
        add(AgentChoice("claude", "Claude Agent", modelCount = 4, badge = "Pro"))
        add(AgentChoice("codex", "Codex", modelCount = 6))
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

    /** Claude with models, favourites and the options card. */
    val claude = ModelPickerState(
        agentId = "claude",
        agentName = "Claude Agent",
        label = "Opus 4.5",
        effortLabel = "High",
        modeId = "default",
        agents = manyAgents,
        models = ModelListState.Loaded(
            models = listOf(
                ModelChoice("opus", "Opus 4.5", "Most capable for complex work", favorite = true),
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

    val composerQueueCollapsed = composerBusy.copy(queue = queue)
    val composerQueueExpanded = composerQueueCollapsed.copy(queueExpanded = true)

    val composerError = composerEmpty.copy(
        notice = ComposerNotice.TurnError(
            message = "The agent process exited (code 1).",
            code = "-32603",
            data = "{\n  \"reason\": \"spawn failed\"\n}",
            detailsOpen = true,
        ),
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
    val composerQuestionMinimized = composerBusy.copy(question = questionSingle.copy(minimized = true))

    val composerAddSheet = composerEmpty.copy(sheet = ComposerSheet.Add)

    val composerModelSheet = composerEmpty.copy(picker = claude.copy(sheetOpen = true))
    val composerModeChoice = composerEmpty.copy(picker = claude.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Option("mode"))))
    val composerProviders = composerEmpty.copy(picker = claude.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Providers)))
    val composerModelsLoading = composerEmpty.copy(picker = claude.copy(sheetOpen = true, models = ModelListState.Loading()))
    val composerModelsFailed = composerEmpty.copy(
        picker = claude.copy(
            sheetOpen = true,
            models = ModelListState.Failed("Claude Agent did not start", "Sign in to Claude to list its models.", listOf("Sign in to Claude Agent", "Try again")),
        ),
    )

    /** `05a-new-chat-launcher`. */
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

    val launcherProjects = launcher.copy(sheet = LauncherSheet.Projects)
    val launcherWorkspace = launcher.copy(sheet = LauncherSheet.Workspace)
    val launcherQuick = launcher.copy(projectName = null, workspace = null)
}
