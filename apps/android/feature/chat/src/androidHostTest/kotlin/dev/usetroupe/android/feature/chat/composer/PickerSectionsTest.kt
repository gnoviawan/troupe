package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.design.AgentLogoSpec
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PickerSectionsTest {
    private val picker = PickerFakes.chat

    private fun names(vararg names: String) = names.map { ModelChoice(it, it) }

    private fun List<ModelRow>.words() = map {
        when (it) {
            is ModelRow.Heading -> "# ${it.title}"
            is ModelRow.Family -> "${it.word} ${it.count}"
            is ModelRow.Model -> it.model.name
        }
    }

    @Test
    fun moreThanTwelvePairsFoldAtTheirPlace() {
        val pairs = List(13) { "Fusion (A$it + B)" }
        val models = names("One", *pairs.toTypedArray(), "Two")
        val folded = modelRows(models)
        assertEquals(listOf("One", "Fusion 13", "Two"), folded.words())
        assertEquals(listOf("One", "Fusion 13") + pairs + "Two", modelRows(models, open = setOf(folded[1].key)).words())
        assertEquals("the search looks inside", listOf("Fusion (A7 + B)"), modelRows(models, "a7").words())
        assertEquals("the picked one is in it", folded[1].key, familyOf(models, "Fusion (A7 + B)"))
        assertNull(familyOf(models, "One"))
    }

    @Test
    fun twelvePairsAndWordsWithoutABracketStayAsTheyAre() {
        val models = names(*Array(12) { "Fusion (A$it + B)" }, *Array(20) { "GPT $it" }, "Default (recommended)")
        assertEquals(models.map { it.name }, modelRows(models).words())
    }

    @Test
    fun theGroupsOfTheAgentAreHeadings() {
        val models = names("a", "b").map { it.copy(group = "Free") } + names("c").map { it.copy(group = "Paid") }
        assertEquals(listOf("# Free", "a", "b", "# Paid", "c"), modelRows(models).words())
        assertEquals("one group says nothing", listOf("a", "b"), modelRows(models.take(2)).words())
    }

    @Test
    fun aModelThatIsListedTwiceIsThereOnce() = assertEquals(listOf("a", "b"), modelRows(names("a", "b", "a")).words())

    @Test
    fun aModelHasAPageWhenThereIsSomethingToSetOrNobodyAskedYet() {
        val devin = ModelSheetFakes.devin
        assertEquals(listOf(true, false, null), listOf("SWE-2", "Adaptive", "SWE-2 Flash").map(devin::canSet))
        fun current(settings: ModelSettings) = devin.copy(settings = settings).canSet("SWE-2.1")
        assertEquals("the agent's own answer counts for the picked one", true, current(devin.settings))
        assertEquals(false, current(ModelSettings.None))
        assertEquals(false, current(ModelSettings.Offered(null)))
        assertNull(current(ModelSettings.Asking))
        assertNull("it can be asked again", current(ModelSettings.Unknown("No answer.", canRetry = true)))
        assertEquals("nobody can be asked", false, current(ModelSettings.Unknown()))
    }

    @Test
    fun aSettingWithNothingToPickIsNone() {
        assertTrue(ModelSettings.None.otherSettings.isEmpty())
        assertTrue("nothing to pick from is no setting", ModelSettings.Offered(null, listOf(AgentOption.Choice("x", "X", "", emptyList()))).otherSettings.isEmpty())
    }

    @Test
    fun theWordsOfAnAccountGetShorterAndKeepHowMuchAndUntilWhen() {
        assertEquals(listOf("5-hour limit, 71% used, resets 18:40", "71% used, resets 18:40", "71%, resets 18:40"), accountWords("5-hour limit, 71% used, resets 18:40"))
        assertEquals(listOf("Signed out. Sign in again."), accountWords("Signed out. Sign in again."))
    }

    @Test
    fun bypassAsksBeforeItIsApplied() {
        val mode = picker.mode!!
        assertEquals(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"), optionPick(mode, "bypassPermissions", picker.agentId))
        assertEquals(ModelPickerEvent.SetOption("mode", "plan"), optionPick(mode, "plan", picker.agentId))
        assertNull("the current value changes nothing", optionPick(mode, "default", picker.agentId))

        var p = picker.reduce(ModelPickerEvent.OpenMode).reduce(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"))
        assertEquals(listOf(ModelSheetRoute.Mode, ModelSheetRoute.ConfirmBypass("mode", "bypassPermissions")), p.path)
        assertEquals("default", p.modeId)
        assertEquals("cancel goes back without a change", listOf<ModelSheetRoute>(ModelSheetRoute.Mode), p.reduce(ModelPickerEvent.Back).path)

        p = p.reduce(ModelPickerEvent.SetOption("mode", "bypassPermissions"))
        assertEquals("bypassPermissions", p.modeId)
        assertFalse("a picked mode closes its sheet", p.sheetOpen)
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
        val sheet = pickerAgents(picker.copy(agents = mixed))
        assertEquals("ready ones, A to Z", listOf("claude", "codex"), sheet.ready.map { it.id })
        assertEquals("setup A to Z ignoring case, then install", listOf("aider", "gemini", "devin"), sheet.more.map { it.id })
        val busy = pickerAgents(ComposerFakes.fakeLongrun)
        assertEquals("all 48 of a busy host", 48, busy.ready.size + busy.more.size)
    }

    @Test
    fun theCurrentAgentStaysOnTheRootEvenWhenItCannotStart() {
        val sheet = pickerAgents(PickerFakes.agentPickerInstall.picker)
        assertTrue(sheet.ready.any { it.id == "devin" })
        assertTrue(sheet.more.none { it.id == "devin" })
    }

    @Test
    fun moreAgentsOpensItsOwnListAndAPickLandsOnTheRoot() {
        val more = picker.reduce(ModelPickerEvent.OpenMoreAgents)
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.MoreAgents), more.path)
        assertTrue(more.reduce(ModelPickerEvent.PickAgent("gemini")).path.isEmpty())
        val left = more.copy(sheetOpen = true).reduce(ModelPickerEvent.OpenAgents)
        assertTrue("another page is no place for the sheet", !left.sheetOpen && left.path.isEmpty())
    }

    @Test
    fun anArmedSwitchReplacesTheEffortWithItsNote() {
        val armed = PickerFakes.chat.copy(label = "\u2192 Codex", note = "next message")
        assertEquals("next message", pillTail(armed))
        assertEquals("High", pillTail(PickerFakes.chat))
        assertTrue(pillDescription(armed).startsWith("\u2192 Codex. next message"))
    }

    @Test
    fun theModesOfAnAgentThatIsReplacedNextAreGone() {
        val armed = PickerFakes.chat.copy(armedId = "codex")
        assertEquals("the one that starts does not take them over", emptyList<LauncherMode>(), armed.launcherModes)
        assertFalse(armed.reduce(ModelPickerEvent.OpenMode).sheetOpen)
        assertTrue(PickerFakes.chat.launcherModes.isNotEmpty())
        assertTrue(PickerFakes.chat.reduce(ModelPickerEvent.OpenMode).sheetOpen)
    }

    @Test
    fun anAgentThatCannotStartSaysWhy() {
        assertNull(agentHint(picker.agent!!))
        assertEquals(
            "It is not on this computer yet.",
            agentHint(PickerFakes.agentPickerInstall.picker.agent!!),
        )
        assertEquals(
            "It is on this computer and not set up yet.",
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
            mode = AgentOption.Choice("mode", "Mode", "turbo", listOf(OptionChoice("turbo", "Turbo")), isMode = true),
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
