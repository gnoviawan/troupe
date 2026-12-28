package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.TROUPE_TOOLS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ComposerLogicTest {
    @Test
    fun sendModeFollowsTheButtonRules() {
        assertEquals(SendMode.SendDisabled, sendMode(busy = false, hasDraft = false, enabled = true, sending = false))
        assertEquals(SendMode.Send, sendMode(busy = false, hasDraft = true, enabled = true, sending = false))
        assertEquals("nothing to stop yet", SendMode.Sending, sendMode(busy = false, hasDraft = false, enabled = true, sending = true))
        assertEquals("the next message waits for this one", SendMode.Sending, sendMode(busy = false, hasDraft = true, enabled = true, sending = true))
        assertEquals("a turn to stop", SendMode.Stop, sendMode(busy = true, hasDraft = false, enabled = true, sending = true))
        assertEquals(SendMode.Queue, sendMode(busy = true, hasDraft = true, enabled = true, sending = true))
        assertEquals(SendMode.SendDisabled, sendMode(busy = false, hasDraft = true, enabled = false, sending = false))
        assertEquals(SendMode.Stop, sendMode(busy = true, hasDraft = false, enabled = true, sending = false))
        assertEquals(SendMode.Queue, sendMode(busy = true, hasDraft = true, enabled = true, sending = false))
        // A closed chat that is still busy can only be stopped.
        assertEquals(SendMode.Stop, sendMode(busy = true, hasDraft = true, enabled = false, sending = false))
        assertEquals("Cancel turn", SendMode.Stop.label)
        assertEquals("Queue message", SendMode.Queue.label)
    }

    @Test
    fun whitespaceDraftCannotBeSent() {
        val state = ComposerFakes.composerEmpty.copy(draft = ComposerDraft("  \n "))
        assertEquals(SendMode.SendDisabled, state.sendMode)
        assertEquals("Composer unavailable", state.copy(enabled = false).placeholder)
        assertEquals("Message Claude Code", state.copy(agentName = "Claude Code").placeholder)
    }

    @Test
    fun draftInsertReplacesTheSelectionAndMovesTheCaret() {
        val draft = ComposerDraft("fix the bug", selectionStart = 4, selectionEnd = 7)
        val next = draft.insert("@")
        assertEquals("fix @ bug", next.text)
        assertEquals(5, next.selectionStart)
        assertEquals(5, next.selectionEnd)
        assertEquals("a\nb", ComposerDraft("a  ").appendBlock(ComposerDraft("b")).text)
        assertEquals("b", ComposerDraft(" ").appendBlock(ComposerDraft("b")).text)
    }

    @Test
    fun permissionTapsInsideTheGuardAreIgnored() {
        assertFalse(permissionTapAllowed(shownAtMs = 1_000, nowMs = 1_399))
        assertTrue(permissionTapAllowed(shownAtMs = 1_000, nowMs = 1_400))
    }

    @Test
    fun queuedSummaryFallsBack() {
        assertEquals("Message with attachments", queuedSummary(QueuedPrompt("1", " ")))
        assertEquals("hi", queuedSummary(QueuedPrompt("1", "hi")))
    }

    @Test
    fun singleChoicePickReplacesAndClearsTypedText() {
        val step = QuestionStep("q", listOf(QuestionOption("a", "A"), QuestionOption("b", "B")), allowFreeText = true, otherText = "mine")
        val picked = step.pick("a").pick("b")
        assertEquals(setOf("b"), picked.selected)
        assertEquals("", picked.otherText)
        val typed = picked.typeOther("something else")
        assertTrue(typed.selected.isEmpty())
        assertEquals(listOf("something else"), typed.answers())
    }

    @Test
    fun multiChoiceTogglesAndKeepsOptionOrder() {
        val step = QuestionStep("q", listOf(QuestionOption("a", "A"), QuestionOption("b", "B"), QuestionOption("c", "C")), multiSelect = true)
        val picked = step.pick("c").pick("a").pick("b").pick("b")
        assertEquals(listOf("a", "c"), picked.answers())
        assertEquals(listOf("a", "c", "extra"), picked.typeOther("  extra ").answers())
        assertEquals(setOf("a", "c"), picked.typeOther("x").selected)
    }

    @Test
    fun questionStepperLabelsAndSkips() {
        val q = ComposerFakes.questionMultiStep
        assertEquals("Next", questionPrimaryLabel(q))
        assertEquals("2 selected", questionStatus(q))
        val last = q.reduce(QuestionEvent.Next)
        assertEquals(2, last.index)
        assertEquals("Answer", questionPrimaryLabel(last))
        val skipped = last.reduce(QuestionEvent.Skip)
        assertEquals(2, skipped.index)
        assertEquals("1 skipped", questionStatus(skipped))
        assertEquals("Answer", questionPrimaryLabel(ComposerFakes.questionSingle))
        // Next does nothing until the step is answered.
        val unanswered = q.copy(index = 2)
        assertEquals(2, unanswered.reduce(QuestionEvent.Next).index)
        assertEquals(0, q.reduce(QuestionEvent.Page(-4)).index)
    }

    @Test
    fun recommendedSuffixBecomesABadge() {
        assertEquals("Vitest" to true, splitRecommended("Vitest (Recommended)"))
        assertEquals("Vitest" to true, splitRecommended("Vitest (recommended) "))
        assertEquals("Vitest" to false, splitRecommended("Vitest"))
    }

    @Test
    fun modelSearch() {
        val models = (ComposerFakes.claude.models as ModelListState.Loaded).models
        assertEquals(listOf("haiku"), filterModels(models, "fast").map { it.id })
        assertEquals(2, filterModels(models, "OPUS").size)
        assertEquals(models, filterModels(models, " "))
        val many = List(40) { ModelChoice("m$it", "Model $it") }
        assertEquals(listOf("m0", "m1", "m2", "m3", "m4"), firstModels(many, "m2").map { it.id })
        assertEquals("the current one is always there", listOf("m0", "m1", "m2", "m3", "m39"), firstModels(many, "m39").map { it.id })
    }

    @Test
    fun aLongAccountNameKeepsItsStartAndItsDomainOnTheButton() {
        assertEquals("a.very.long.a…rk@example.com", "a.very.long.address.for.work@example.com".shortened())
        assertEquals("me@example.com", "me@example.com".shortened())
    }

    @Test
    fun modeLabelsAndPillDescription() {
        assertEquals("Ask first", modeChipLabel("default", "Default"))
        assertEquals("Plan", modeChipLabel("plan", "Plan"))
        assertEquals("Opus 4.5. High. Claude Agent", pillDescription(ComposerFakes.claude))
    }

    @Test
    fun pickerNavigationIsLocal() {
        var p = ComposerFakes.claude.reduce(ModelPickerEvent.Open)
        assertTrue(p.sheetOpen)
        p = p.reduce(ModelPickerEvent.OpenOption("context"))
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.Option("context")), p.path)
        p = p.reduce(ModelPickerEvent.SetOption("context", "1m"))
        assertTrue(p.path.isEmpty())
        assertTrue("an option goes back to the sheet", p.sheetOpen)
        assertEquals("1m", (p.options[3] as AgentOption.Choice).value)
        p = p.reduce(ModelPickerEvent.QueryChanged("son"))
        assertEquals("son", p.query)
        p = p.reduce(ModelPickerEvent.PickAgent("codex"))
        assertEquals("the agent is the wiring's to change", "claude", p.agentId)
        assertTrue("another agent changes the sheet and does not close it", p.sheetOpen)
        assertEquals("", p.query)
        p = p.reduce(ModelPickerEvent.ToggleOption("fast", true))
        assertTrue((p.options[2] as AgentOption.Toggle).checked)
        p = p.reduce(ModelPickerEvent.SelectModel("sonnet"))
        assertFalse(p.sheetOpen)
        p = p.reduce(ModelPickerEvent.OpenMode)
        assertTrue(p.sheetOpen)
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.Mode), p.path)
        p = p.reduce(ModelPickerEvent.SetOption("mode", "plan"))
        assertEquals("plan", (p.options[1] as AgentOption.Choice).value)
        assertFalse("a mode is one tap", p.sheetOpen)
        assertFalse(ComposerFakes.claude.copy(enabled = false).reduce(ModelPickerEvent.Open).sheetOpen)
    }

    @Test
    fun composerReducerHandlesLocalEvents() {
        var s = ComposerFakes.composerQueue
        s = s.reduce(ComposerEvent.EditQueued("q1"))
        assertEquals("Also cover the logout path", s.draft.text)
        // Prompts with attachments cannot be edited back into the draft.
        assertEquals(s.draft, s.reduce(ComposerEvent.EditQueued("q3")).draft)
        s = s.reduce(ComposerEvent.OpenAddSheet).reduce(ComposerEvent.Assist(AssistEvent.OpenPage(AddPage.Tools)))
        assertEquals(ComposerSheet.Add, s.sheet)
        s = s.reduce(ComposerEvent.Assist(AssistEvent.PickTool(TROUPE_TOOLS.first(), null)))
        assertNull(s.sheet)
        assertEquals("Also cover the logout path Browser ", s.draft.text)
        val err = ComposerFakes.composerError.reduce(ComposerEvent.ToggleErrorDetails)
        assertFalse((err.notice as ComposerNotice.TurnError).detailsOpen)
        assertNull(err.reduce(ComposerEvent.DismissError).notice)
        assertEquals(ComposerFakes.composerStopped, ComposerFakes.composerStopped.reduce(ComposerEvent.DismissError))
    }

    @Test
    fun launcherCanLaunchRules() {
        val base = ComposerFakes.launcherTyping
        assertTrue(base.canLaunch)
        assertFalse(ComposerFakes.launcher.canLaunch)
        assertFalse(base.copy(agentReady = false).canLaunch)
        val ws = base.workspace!!
        assertFalse(base.copy(workspace = ws.copy(mode = WorkspaceMode.Existing)).canLaunch)
        assertTrue(base.copy(workspace = ws.copy(mode = WorkspaceMode.Existing, worktree = LauncherWorktree("/w/feat-x", "feat-x", "feat-x"))).canLaunch)
        assertFalse(base.copy(workspace = ws.copy(mode = WorkspaceMode.New, baseBranch = null)).canLaunch)
        assertTrue(base.copy(workspace = null).canLaunch)
        assertEquals("What should we build?", base.heroText)
        assertEquals("What should we build?", ComposerFakes.launcherQuick.heroText)
    }

    @Test
    fun launcherHeroSaysWhereTheChatRuns() {
        val base = ComposerFakes.launcher.copy(projectName = "troupe-web", computerName = "thio-desktop")
        assertEquals("Runs on thio-desktop in troupe-web.", base.heroDetail)
        assertEquals("Runs on thio-desktop.", base.copy(projectName = null).heroDetail)
        assertEquals("Runs in troupe-web.", base.copy(computerName = null).heroDetail)
        assertEquals(null, base.copy(projectName = null, computerName = null).heroDetail)
    }

    @Test
    fun launcherReducerSkipsDisabledWorkspaceModes() {
        val s = ComposerFakes.launcherWorkspace
        assertEquals("not in the list", s, s.reduce(LauncherEvent.UseWorktree("/w/feat-x")))
        val next = s.reduce(LauncherEvent.UseNewWorktree)
        assertEquals(WorkspaceMode.New, next.workspace?.mode)
        assertNull(next.sheet)
    }

    @Test
    fun bannerCopy() {
        assertEquals(
            "Troupe will install the pinned @google/gemini-cli package in its host cache.",
            LauncherBanner.installRequired("Gemini CLI", "@google/gemini-cli").body,
        )
        assertEquals("Gemini CLI needs a local ACP binary before it can start chats.", LauncherBanner.installRequired("Gemini CLI").body)
        assertEquals("Installing…", LauncherBanner.installRequired("x", installing = true).actions.single().label)
        assertEquals("This ACP agent is not available on this platform.", LauncherBanner.unavailable(null).title)
        val auth = LauncherBanner.authRequired("Claude", null, listOf("A", "B"))
        assertEquals(listOf("A", "B", "Retry"), auth.actions.map { it.label })
        assertTrue(auth.actions[1].primary)
    }
}
