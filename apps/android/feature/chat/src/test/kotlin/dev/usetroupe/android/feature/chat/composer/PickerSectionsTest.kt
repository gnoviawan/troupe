package dev.usetroupe.android.feature.chat.composer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PickerSectionsTest {
    private val picker = PickerFakes.chat

    @Test
    fun settingsShowEffortModeBypassAndFastInTheAgentsOwnIds() {
        val rows = pickerSheet(picker).settings
        val effort = rows[0] as SettingRow.Segmented
        assertEquals("thought_level", effort.optionId)
        assertTrue("Effort sits beside its label", effort.inline)
        assertEquals(listOf("Low", "Medium", "High"), effort.segments.map { it.label })
        assertEquals("high", effort.value)

        val mode = rows[1] as SettingRow.Segmented
        assertEquals("mode", mode.optionId)
        assertFalse(mode.inline)
        assertEquals("Bypass is not one of the mode segments", listOf("Ask first", "Accept edits", "Plan only"), mode.segments.map { it.label })

        val bypass = rows[2] as SettingRow.Bypass
        assertEquals(SettingRow.Bypass("mode", "Bypass permissions", "bypassPermissions", on = false), bypass)

        assertEquals(SettingRow.Toggle("fast", "Fast replies", checked = false), rows[3])
        assertEquals(4, rows.size)
    }

    @Test
    fun settingsTheAgentDoesNotOfferAreHidden() {
        assertTrue(pickerSheet(picker.copy(options = emptyList())).settings.isEmpty())
        val onlyFast = pickerSheet(picker.copy(options = listOf(AgentOption.Toggle("fast", "Fast replies", true)))).settings
        assertEquals(listOf<SettingRow>(SettingRow.Toggle("fast", "Fast replies", true)), onlyFast)
        assertTrue("a search hides the settings", pickerSheet(picker.copy(query = "opus")).settings.isEmpty())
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
        assertEquals("a risky current mode names no safe choice", SettingRow.Choices("mode", "Mode", null), rows[1])
        assertEquals(SettingRow.Bypass("mode", "bypassPermissions", "bypassPermissions", on = true), rows[2])
    }

    @Test
    fun bypassAsksBeforeItIsApplied() {
        val mode = picker.options[1] as AgentOption.Choice
        assertEquals(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"), optionPick(mode, "bypassPermissions"))
        assertEquals(ModelPickerEvent.SetOption("mode", "plan"), optionPick(mode, "plan"))
        assertNull("the current value changes nothing", optionPick(mode, "default"))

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
    fun agentsShowAsOneRowOfTilesWithTheCurrentOneMarked() {
        val row = pickerSheet(picker).agents
        assertFalse(row.more)
        assertEquals(listOf("claude", "codex", "gemini", "opencode"), row.tiles.map { it.agent.id })
        assertEquals(listOf(true, false, false, false), row.tiles.map { it.current })
        assertEquals(listOf(false, false, false, true), row.tiles.map { it.needsInstall })

        val chatOnly = pickerSheet(picker.copy(agents = picker.agents.take(1))).agents
        assertEquals("an open chat shows its own agent", listOf("claude"), chatOnly.tiles.map { it.agent.id })
    }

    @Test
    fun manyAgentsEndInMoreAndKeepTheCurrentOneVisible() {
        val many = picker.agents + (1..6).map { AgentChoice("reg-$it", "Registry $it", group = AgentGroup.Install) }
        val row = agentRow(many, currentId = "reg-5")
        assertTrue(row.more)
        assertEquals(listOf("claude", "codex", "reg-5"), row.tiles.map { it.agent.id })
        assertEquals(AGENT_TILE_COLUMNS - 1, row.tiles.size)
        assertEquals(listOf("claude", "codex", "gemini"), agentRow(many, currentId = "codex").tiles.map { it.agent.id })
    }

    @Test
    fun anAgentThatCannotStartSaysWhereToSetItUp() {
        assertNull(pickerSheet(picker).hint)
        assertEquals(
            "OpenCode isn't on this computer yet. Add it in Troupe on the computer.",
            pickerSheet(PickerFakes.agentPickerInstall.picker).hint,
        )
        assertEquals(
            "Gemini CLI needs setup. Finish it in Troupe on the computer.",
            agentHint(AgentChoice("gemini", "Gemini CLI", group = AgentGroup.Setup)),
        )
    }

    @Test
    fun searchShowsOnlyForALongModelList() {
        assertFalse(pickerSheet(picker).showSearch)
        val long = ModelListState.Loaded((1..13).map { ModelChoice("m$it", "Model $it") }, "m1")
        assertTrue(pickerSheet(picker.copy(models = long)).showSearch)
        assertTrue("a typed search keeps the field", pickerSheet(picker.copy(query = "x")).showSearch)
    }

    @Test
    fun theContextRowNamesTheWorkspaceAndBranch() {
        val ws = LauncherWorkspace(branch = "main")
        assertEquals("Current checkout", contextDetail(ws))
        assertEquals("main", contextBranch(ws))
        assertEquals("from dev", contextBranch(ws.copy(mode = WorkspaceMode.New, baseBranch = "dev")))
        assertNull(contextDetail(null))
        assertNull(contextBranch(null))
        assertEquals("Recent in troupe-web", PickerFakes.newChat.recentTitle)
        assertEquals("Recent quick chats", PickerFakes.newChat.copy(projectName = null).recentTitle)
    }
}
