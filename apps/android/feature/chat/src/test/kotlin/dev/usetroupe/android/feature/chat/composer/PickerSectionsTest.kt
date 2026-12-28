package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.design.AgentLogoSpec
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PickerSectionsTest {
    private val picker = PickerFakes.chat

    @Test
    fun settingsShowEffortThenTheModeRowThenFastInTheAgentsOwnIds() {
        val rows = pickerSheet(picker).settings
        val effort = rows[0] as SettingRow.Segmented
        assertEquals("thought_level", effort.optionId)
        assertEquals(listOf("Low", "Medium", "High"), effort.segments.map { it.label })
        assertEquals("high", effort.value)

        assertEquals(SettingRow.Mode("mode", "Mode", "default", "Ask first"), rows[1])
        assertEquals(SettingRow.Toggle("fast", "Fast replies", checked = false), rows[2])
        assertEquals(3, rows.size)
    }

    @Test
    fun settingsTheAgentDoesNotOfferAreHidden() {
        assertTrue(pickerSheet(picker.copy(options = emptyList())).settings.isEmpty())
        val onlyFast = pickerSheet(picker.copy(options = listOf(AgentOption.Toggle("fast", "Fast replies", true)))).settings
        assertEquals(listOf<SettingRow>(SettingRow.Toggle("fast", "Fast replies", true)), onlyFast)
    }

    @Test
    fun aLongChoiceListFallsBackToARowThatOpensIt() {
        val context = AgentOption.Choice(
            id = "context",
            label = "Context window",
            value = "200k",
            choices = listOf("50k", "100k", "200k", "1m").map { OptionChoice(it, it.uppercase()) },
        )
        val modes = AgentOption.Choice(
            id = "mode",
            label = "Mode",
            value = "bypassPermissions",
            isMode = true,
            choices = listOf("default", "acceptEdits", "plan", "auto", "bypassPermissions").map { OptionChoice(it, it) },
        )
        val rows = settingRows(listOf(context, modes))
        assertEquals(SettingRow.Choices("context", "Context window", "200K"), rows[0])
        assertEquals("the mode row names a risky mode too", SettingRow.Mode("mode", "Mode", "bypassPermissions", "bypassPermissions"), rows[1])
    }

    @Test
    fun bypassAsksBeforeItIsApplied() {
        val mode = picker.options[1] as AgentOption.Choice
        assertEquals(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"), optionPick(mode, "bypassPermissions", picker.agentId))
        assertEquals(ModelPickerEvent.SetOption("mode", "plan"), optionPick(mode, "plan", picker.agentId))
        assertNull("the current value changes nothing", optionPick(mode, "default", picker.agentId))

        var p = picker.reduce(ModelPickerEvent.Open).reduce(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"))
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.ConfirmBypass("mode", "bypassPermissions")), p.path)
        assertEquals("default", (p.options[1] as AgentOption.Choice).value)
        assertTrue("cancel goes back without a change", p.reduce(ModelPickerEvent.Back).path.isEmpty())

        p = p.reduce(ModelPickerEvent.SetOption("mode", "bypassPermissions"))
        assertTrue(p.path.isEmpty())
        assertEquals("bypassPermissions", (p.options[1] as AgentOption.Choice).value)
        assertTrue("the sheet stays open on its root", p.sheetOpen)

        val fromList = picker.reduce(ModelPickerEvent.OpenOption("mode"))
            .reduce(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"))
            .reduce(ModelPickerEvent.SetOption("mode", "bypassPermissions"))
        assertTrue("a confirm from the choice list lands on the root", fromList.path.isEmpty())
    }

    @Test
    fun readyAgentsSitOnTheRootAndTheRestWaitBehindMore() {
        val mixed = listOf(
            AgentChoice("devin", "Devin", group = AgentGroup.Install),
            AgentChoice("gemini", "Gemini CLI", group = AgentGroup.Setup),
            AgentChoice("aider", "aider", group = AgentGroup.Setup),
            AgentChoice("codex", "Codex"),
            AgentChoice("claude", "Claude Code"),
        )
        val sheet = pickerSheet(picker.copy(agents = mixed))
        assertEquals("ready ones, A to Z", listOf("claude", "codex"), sheet.agents.map { it.id })
        assertEquals("setup A to Z ignoring case, then install", listOf("aider", "gemini", "devin"), sheet.more.map { it.id })
        val busy = pickerSheet(ComposerFakes.fakeLongrun)
        assertEquals("all 48 of a busy host", 48, busy.agents.size + busy.more.size)
    }

    @Test
    fun theCurrentAgentStaysOnTheRootEvenWhenItCannotStart() {
        val sheet = pickerSheet(PickerFakes.agentPickerInstall.picker)
        assertTrue(sheet.agents.any { it.id == "devin" })
        assertTrue(sheet.more.none { it.id == "devin" })
    }

    @Test
    fun moreAgentsOpensItsOwnListAndAPickLandsOnTheRoot() {
        val more = picker.reduce(ModelPickerEvent.OpenMoreAgents)
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.MoreAgents), more.path)
        assertTrue(more.reduce(ModelPickerEvent.PickAgent("gemini")).path.isEmpty())
    }

    @Test
    fun anArmedSwitchReplacesTheEffortWithItsNote() {
        val armed = PickerFakes.chat.copy(label = "\u2192 Codex", note = "next message")
        assertEquals("next message", pillTail(armed))
        assertEquals("High", pillTail(PickerFakes.chat))
        assertTrue(pillDescription(armed).startsWith("\u2192 Codex. next message"))
    }

    @Test
    fun anAgentThatCannotStartSaysWhereToSetItUp() {
        assertNull(pickerSheet(picker).hint)
        assertEquals(
            "Devin isn't on this computer yet. Add it in Troupe on the computer.",
            pickerSheet(PickerFakes.agentPickerInstall.picker).hint,
        )
        assertEquals(
            "Gemini CLI needs setup. Finish it in Troupe on the computer.",
            agentHint(AgentChoice("gemini", "Gemini CLI", group = AgentGroup.Setup)),
        )
    }

    @Test
    fun theChipShowsTheEffortOnlyWithAModel() {
        assertEquals("High", pillEffort(picker))
        assertNull(pillEffort(picker.copy(models = ModelListState.NoChoice)))
        assertTrue(isRiskyMode("acp-registry:claude-acp", "bypassPermissions"))
    }

    @Test
    fun everyAgentsModeThatNeverAsksNeedsAYes() {
        fun pick(agent: String, now: String, value: String) =
            optionPick(AgentOption.Choice("mode", "Mode", now, listOf(now, value).map { OptionChoice(it, it) }, isMode = true), value, "acp-registry:$agent")
        assertEquals(ModelPickerEvent.RequestBypass("mode", "bypass"), pick("devin", "accept-edits", "bypass"))
        assertEquals(ModelPickerEvent.RequestBypass("mode", "auto"), pick("goose", "approve", "auto"))
        assertEquals(ModelPickerEvent.RequestBypass("mode", "autopilot"), pick("github-copilot-cli", "ask", "autopilot"))
        assertEquals("the same name in Claude reviews itself", ModelPickerEvent.SetOption("mode", "auto"), pick("claude-acp", "default", "auto"))
        assertEquals("no yes for less than it does already", ModelPickerEvent.SetOption("mode", "plan"), pick("opencode", "build", "plan"))
    }

    @Test
    fun aModeTheAppCannotJudgeSaysSo() {
        assertEquals("May not ask first. Goes fast", modeDetail("acp-registry:somebody", "turbo", "Goes fast"))
        assertEquals("May not ask first", modeDetail("acp-registry:somebody", "auto", null))
        assertEquals("Goes fast", modeDetail("acp-registry:claude-acp", "acceptEdits", "Goes fast"))
        val picker = picker.copy(
            agentId = "acp-registry:somebody",
            options = listOf(AgentOption.Choice("mode", "Mode", "turbo", listOf(OptionChoice("turbo", "Turbo")), isMode = true)),
        )
        assertEquals("Sonnet 4.5. High. Claude Code", pillDescription(picker))
        assertEquals("May not ask first", modeWarning(picker.agentId, "turbo"))
        assertTrue(picker.launcherModes.single().unknown)
    }

    @Test
    fun dictationJoinsTheDraftWithOneSpace() {
        assertEquals("fix the footer", ComposerDraft("").insertDictation("fix the footer").text)
        assertEquals("Now fix the footer", ComposerDraft("Now").insertDictation("fix the footer").text)
        assertEquals("Now fix", ComposerDraft("Now ").insertDictation("fix").text)
        assertEquals("a b c", ComposerDraft("a c", selectionStart = 1).insertDictation("b").text)
    }

    @Test
    fun theWaveformAndClockReadTheRecognizer() {
        assertEquals("0:07", voiceClock(7_400))
        assertEquals("1:05", voiceClock(65_000))
        assertEquals(VOICE_BARS, voiceBars(emptyList()).size)
        assertEquals(1f, voiceBars(List(50) { 1f }).last())
        assertEquals(0.08f, voiceLevel(-10f))
        assertEquals(1f, voiceLevel(20f))
    }

    @Test
    fun theContextRowNamesTheWorkspaceAndBranch() {
        val ws = LauncherWorkspace(branch = "main")
        assertEquals("main", ws.label)
        assertEquals("New worktree", ws.copy(mode = WorkspaceMode.New, baseBranch = "dev").label)
    }

    @Test
    fun theModesOfAnAgentSetUpByHandAreThoseOfItsTemplate() {
        val goose = AgentLogoSpec(templateId = "goose")
        val mine = picker.copy(agentId = "my-goose", agents = listOf(AgentChoice("my-goose", "My Goose", logo = goose)), agentLogo = AgentLogoSpec(templateId = "claude-acp"))
        assertEquals("its own template, not the agent the next message goes to", "goose", mine.modeAgent)
        assertTrue("auto never asks in Goose", isRiskyMode(mine.modeAgent, "auto"))
        assertTrue("the config id says nothing", isUnknownMode(mine.agentId, "auto"))
        assertEquals("my-agent", mine.copy(agentId = "my-agent", agents = emptyList()).modeAgent)
    }
}
