package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.design.AgentLogoSpec

/** States for the new chat and agent picker screenshots, modelled on `c-new-chat` and `c-agent-picker`. */
object PickerFakes {
    /** An Indonesian phone with an English keyboard, and the Indonesian pack not downloaded. */
    val dictationLanguages = VoiceLanguages(
        current = "id-ID",
        spoken = listOf("id-ID", "en-US"),
        others = listOf("nl-NL", "en-GB", "ja-JP", "jv-ID", "ms-MY", "su-ID"),
        downloadable = listOf("id-ID"),
    )

    private val claudeLogo = AgentLogoSpec(templateId = "claude-acp")
    private val geminiLogo = AgentLogoSpec(templateId = "gemini")

    val agents: List<AgentChoice> = listOf(
        AgentChoice("claude", "Claude Code", logo = claudeLogo),
        AgentChoice("codex", "Codex", logo = AgentLogoSpec(templateId = "codex-acp")),
        AgentChoice("gemini", "Gemini CLI", logo = geminiLogo),
        AgentChoice("opencode", "OpenCode", logo = AgentLogoSpec(templateId = "opencode")),
        AgentChoice("cursor", "Cursor", logo = AgentLogoSpec(templateId = "cursor")),
        AgentChoice("devin", "Devin", group = AgentGroup.Install),
    )

    private val effort = AgentOption.Choice(
        id = "thought_level",
        label = "Effort",
        value = "high",
        choices = listOf(OptionChoice("low", "Low"), OptionChoice("medium", "Medium"), OptionChoice("high", "High"), OptionChoice("max", "Max")),
    )

    private val mode = AgentOption.Choice(
        id = "mode",
        label = "Mode",
        value = "default",
        isMode = true,
        choices = listOf(
            OptionChoice("default", "Default", "Asks before edits and commands"),
            OptionChoice("acceptEdits", "Accept edits", "Edits files, asks before commands"),
            OptionChoice("plan", "Plan", "Reads and plans, changes nothing"),
            OptionChoice("bypassPermissions", "Bypass permissions", "Runs everything without asking"),
        ),
    )

    /** The chat's picker on Claude Code (chat spec v2 B1): models, Effort, Mode, Fast replies. */
    val chat = ModelPickerState(
        agentId = "claude",
        agentName = "Claude Code",
        agentLogo = claudeLogo,
        label = "Sonnet 4.5",
        effortLabel = "High",
        modeId = "default",
        agents = agents,
        models = ModelListState.Loaded(
            listOf(
                ModelChoice("sonnet", "Sonnet 4.5", "Best for everyday tasks"),
                ModelChoice("opus", "Opus 4.5", "Most capable for complex work"),
                ModelChoice("haiku", "Haiku 4.5", "Fastest for quick answers"),
            ),
            currentModelId = "sonnet",
        ),
        options = listOf(effort, mode, AgentOption.Toggle("fast", "Fast replies", checked = false)),
        account = AccountUse("Work account", "5-hour limit, 71% used, resets 18:40", 0.71f),
        computer = "Studio",
    )

    /** `c-model`: how full the chat's context is. */
    val context = ContextMeter(used = 124_000, size = 200_000, canCompact = true)

    /** Before Send, on the model and effort of this agent's last chat. */
    val beforeStartKnown = chat.copy(modeId = null, options = listOf(effort), emptyChat = true)

    /** Before Send on an agent with no chats yet: only its name is known. */
    val beforeStart = chat.copy(label = chat.agentName, effortLabel = null, modeId = null, models = ModelListState.UntilStart, options = emptyList(), emptyChat = true)

    private val recent = listOf(
        LauncherRecentChat("c1", "Fix the flaky login test", "Claude Code", claudeLogo, RecentStatus.Working),
        LauncherRecentChat("c2", "Write the release notes", "Gemini CLI", geminiLogo, RecentStatus.Done, time = "6:02 PM"),
    )

    /**
     * `c-new-chat`: two recent chats, a typed draft and the project chip. No workspace or branch:
     * the host sends neither to this client, so the live launcher has none either.
     */
    val newChat = LauncherUiState(
        projectName = "troupe-web",
        picker = beforeStartKnown,
        draft = ComposerDraft("Add a retry to the upload client when the network drops for a moment"),
        projects = listOf(LauncherProject("p1", "troupe-web"), LauncherProject("p2", "billing-api")),
        projectId = "p1",
        recent = recent,
    )

    /**
     * `c-agent-picker`: the sheet with models and settings. Only a running chat has them, so this
     * is the chat composer's sheet, not New chat's.
     */
    val agentPicker = ComposerUiState(picker = chat.copy(sheetOpen = true), context = context)

    /** 40 models, so the list has a search field. */
    val agentPickerMany = agentPicker.copy(
        picker = chat.copy(
            sheetOpen = true,
            models = ModelListState.Loaded(
                (1..40).map { ModelChoice("m$it", "Provider ${(it - 1) / 8 + 1} model ${it}B", "Context of ${it * 32}K tokens") },
                currentModelId = "m3",
            ),
        ),
    )

    /** An agent whose computer keeps no accounts for it, and that tells no context. */
    val agentPickerNoUsage = agentPicker.copy(picker = chat.copy(sheetOpen = true, account = null), context = null)

    /** Nearly used up, on an account named by its email. */
    val agentPickerNearLimit = agentPicker.copy(
        picker = chat.copy(
            sheetOpen = true,
            account = AccountUse("a.very.long.address.for.work@example.com", "Opus weekly limit, 96% used, resets tomorrow 02:10", 0.96f, near = true),
        ),
        context = ContextMeter(used = 191_000, size = 200_000, canCompact = true),
    )

    /** New chat's own sheet before Send: the agents, and the default model note. */
    val agentPickerBeforeStart = newChat.copy(picker = beforeStart.copy(sheetOpen = true))

    /** Devin picked but not installed: the way to the Agents page stands in place of the models. */
    val agentPickerInstall = newChat.copy(
        agentReady = false,
        picker = beforeStart.copy(agentId = "devin", agentName = "Devin", agentLogo = null, sheetOpen = true),
    )

    /** New chat, on a computer with two agents nobody saved yet: behind the plus, where a chat can start on them all the same. */
    val agentPickerMore = newChat.copy(
        picker = beforeStart.copy(
            sheetOpen = true,
            path = listOf(ModelSheetRoute.MoreAgents),
            agents = agents + listOf("cline" to "Cline", "goose" to "Goose").map { (id, name) -> AgentChoice(id, name, AgentGroup.Setup, pickable = true) },
        ),
    )

    /** A switch to Codex armed for the next message (S2 sets it). */
    val armed = ComposerUiState(picker = chat.copy(label = "\u2192 Codex", note = "next message", agentLogo = AgentLogoSpec(templateId = "codex-acp"), armedId = "codex"), agentName = "Claude Code")

    /** The sheet after Codex was picked in a chat on Claude Code. */
    val agentPickerArmed = agentPicker.copy(picker = armed.picker.copy(sheetOpen = true))

    /** `c-mode`: the mode sheet. */
    val agentPickerModes = agentPicker.copy(picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Mode)))

    /** The pill with Bypass on: the warning shield. */
    val bypass = chat.copy(modeId = "bypassPermissions", options = chat.options.map { if (it is AgentOption.Choice && it.isMode) it.copy(value = "bypassPermissions") else it })

    /** A chat composer idle on Claude Code, as v2 shows it under every flow. */
    val idle = ComposerUiState(picker = chat, agentName = "Claude Code")

    /** A turn running with nothing typed: Stop in the send slot. */
    val working = idle.copy(busy = true)

    /** Bypass tapped: the sheet asks before it is applied. */
    val agentPickerConfirm = agentPicker.copy(
        picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Mode, ModelSheetRoute.ConfirmBypass("mode", "bypassPermissions"))),
    )
}
