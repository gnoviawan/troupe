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
        choices = listOf(OptionChoice("low", "Low"), OptionChoice("medium", "Medium"), OptionChoice("high", "High")),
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
    )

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
    val agentPicker = ComposerUiState(picker = chat.copy(sheetOpen = true))

    /** New chat's own sheet before Send: the agents, and the default model note. */
    val agentPickerBeforeStart = newChat.copy(picker = beforeStart.copy(sheetOpen = true))

    /** Devin picked but not installed: `Not installed` on its row and the hint under the list. */
    val agentPickerInstall = newChat.copy(
        agentReady = false,
        picker = beforeStart.copy(agentId = "devin", agentName = "Devin", agentLogo = null, sheetOpen = true),
    )

    /** The agents that cannot start yet, behind "More agents". */
    val agentPickerMore = agentPicker.copy(picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.MoreAgents)))

    /** A switch to Codex armed for the next message (S2 sets it). */
    val armed = ComposerUiState(picker = chat.copy(label = "\u2192 Codex", note = "next message", agentLogo = AgentLogoSpec(templateId = "codex-acp")), agentName = "Claude Code")

    /** B2: the model sub-sheet. */
    val agentPickerModels = agentPicker.copy(picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Models)))

    /** B3: the mode sub-sheet. */
    val agentPickerModes = agentPicker.copy(picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Option("mode"))))

    /** The pill with Bypass on: the warning shield. */
    val bypass = chat.copy(modeId = "bypassPermissions", options = chat.options.map { if (it is AgentOption.Choice && it.isMode) it.copy(value = "bypassPermissions") else it })

    /** A chat composer idle on Claude Code, as v2 shows it under every flow. */
    val idle = ComposerUiState(picker = chat, agentName = "Claude Code")

    /** A turn running with nothing typed: Stop in the send slot. */
    val working = idle.copy(busy = true)

    /** Bypass tapped: the sheet asks before it is applied. */
    val agentPickerConfirm = agentPicker.copy(
        picker = chat.copy(sheetOpen = true, path = listOf(ModelSheetRoute.ConfirmBypass("mode", "bypassPermissions"))),
    )
}
