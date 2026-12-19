package dev.usetroupe.android.feature.chat.composer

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
        assertEquals(SendMode.SendDisabled, sendMode(busy = false, hasDraft = true, enabled = true, sending = true))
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
        assertEquals("Ask anything…", state.placeholder)
    }

    @Test
    fun draftInsertReplacesTheSelectionAndMovesTheCaret() {
        val draft = ComposerDraft("fix the bug", selectionStart = 4, selectionEnd = 7)
        val next = draft.insert("@")
        assertEquals("fix @ bug", next.text)
        assertEquals(5, next.selectionStart)
        assertEquals(5, next.selectionEnd)
        assertEquals("a\nb", ComposerDraft("a  ").appendBlock("b").text)
        assertEquals("b", ComposerDraft(" ").appendBlock("b").text)
    }

    @Test
    fun permissionButtonsOrderAllowsThenOthersThenRejects() {
        val layout = permissionLayout(
            listOf(
                PermissionChoice("r", "Reject", PermissionKind.RejectOnce),
                PermissionChoice("x", "Explain", PermissionKind.Other),
                PermissionChoice("a", "Always allow", PermissionKind.AllowAlways),
                PermissionChoice("o", "Allow once", PermissionKind.AllowOnce),
            ),
        )
        assertEquals(listOf("a", "o", "x", "r"), layout.buttons.map { it.first.optionId })
        assertEquals(
            listOf(PermissionButtonKind.SecondaryAllow, PermissionButtonKind.PrimaryAllow, PermissionButtonKind.Other, PermissionButtonKind.Reject),
            layout.buttons.map { it.second },
        )
        assertFalse(layout.showCancel)
        assertTrue(layout.showFooter)
    }

    @Test
    fun withoutAllowOnceTheFirstAllowIsPrimaryAndNoRejectMeansCancel() {
        val layout = permissionLayout(listOf(PermissionChoice("a", "Always allow", PermissionKind.AllowAlways)))
        assertEquals(PermissionButtonKind.PrimaryAllow, layout.buttons.single().second)
        assertTrue(layout.showCancel)
        assertFalse(layout.showFooter)
        assertTrue(permissionLayout(emptyList()).showCancel)
    }

    @Test
    fun permissionTapsInsideTheGuardAreIgnored() {
        assertFalse(permissionTapAllowed(shownAtMs = 1_000, nowMs = 1_399))
        assertTrue(permissionTapAllowed(shownAtMs = 1_000, nowMs = 1_400))
    }

    @Test
    fun queueDropIndexTakesASlotPastTheMidline() {
        val rows = listOf(44f, 44f, 44f, 44f)
        assertEquals(0, queueDropIndex(0, 21f, rows))
        assertEquals(1, queueDropIndex(0, 23f, rows))
        assertEquals(2, queueDropIndex(0, 67f, rows))
        assertEquals(3, queueDropIndex(0, 500f, rows))
        assertEquals(3, queueDropIndex(3, -21f, rows))
        assertEquals(2, queueDropIndex(3, -23f, rows))
        assertEquals(0, queueDropIndex(3, -500f, rows))
        assertEquals(1, queueDropIndex(1, 0f, rows))
        assertEquals(7, queueDropIndex(7, 50f, rows))
    }

    @Test
    fun queuedSummaryFallsBack() {
        assertEquals("(queued message)", queuedSummary(QueuedPrompt("1", " ")))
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
        assertEquals("Submit 2 answers", questionPrimaryLabel(last))
        val skipped = last.reduce(QuestionEvent.Skip)
        assertEquals(2, skipped.index)
        assertEquals("1 skipped", questionStatus(skipped))
        assertEquals("Submit", questionPrimaryLabel(ComposerFakes.questionSingle))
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
    fun modelSearchAndProviderValue() {
        val models = (ComposerFakes.claude.models as ModelListState.Loaded).models
        assertEquals(listOf("haiku"), filterModels(models, "fast").map { it.id })
        assertEquals(2, filterModels(models, "OPUS").size)
        assertEquals(models, filterModels(models, " "))
        assertEquals("48 available", providerValue(ComposerFakes.fakeLongrun))
        assertEquals("Loading…", providerValue(ComposerFakes.claude.copy(models = ModelListState.Loading())))
        assertEquals("Not loaded", providerValue(ComposerFakes.claude.copy(models = ModelListState.Failed("x"))))
        assertNull(providerValue(ComposerFakes.claude.copy(agents = emptyList())))
        assertEquals("1 model", modelCountLabel(1))
        assertEquals("6 models", modelCountLabel(6))
    }

    @Test
    fun modeLabelsAndPillDescription() {
        assertEquals("Ask first", modeChipLabel("default", "Default"))
        assertEquals("Plan", modeChipLabel("plan", "Plan"))
        assertEquals("Opus 4.5. High. Ask first mode. Claude Agent", pillDescription(ComposerFakes.claude))
    }

    @Test
    fun pickerNavigationIsLocal() {
        var p = ComposerFakes.claude.reduce(ModelPickerEvent.Open)
        assertTrue(p.sheetOpen)
        p = p.reduce(ModelPickerEvent.OpenOption("mode"))
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.Option("mode")), p.path)
        p = p.reduce(ModelPickerEvent.SetOption("mode", "plan"))
        assertTrue(p.path.isEmpty())
        assertEquals("plan", (p.options[1] as AgentOption.Choice).value)
        p = p.reduce(ModelPickerEvent.OpenProviders).reduce(ModelPickerEvent.PickAgent("codex"))
        assertEquals("codex", p.viewingAgentId)
        assertTrue(p.path.isEmpty())
        // Agents that need setup or install stay on the providers view for the host to handle.
        val setup = p.reduce(ModelPickerEvent.OpenProviders).reduce(ModelPickerEvent.PickAgent("gemini"))
        assertEquals(listOf<ModelSheetRoute>(ModelSheetRoute.Providers), setup.path)
        p = p.reduce(ModelPickerEvent.ToggleOption("fast", true))
        assertTrue((p.options[2] as AgentOption.Toggle).checked)
        p = p.reduce(ModelPickerEvent.SelectModel("sonnet"))
        assertFalse(p.sheetOpen)
        assertFalse(ComposerFakes.claude.copy(enabled = false).reduce(ModelPickerEvent.Open).sheetOpen)
    }

    @Test
    fun composerReducerHandlesLocalEvents() {
        var s = ComposerFakes.composerQueueCollapsed
        s = s.reduce(ComposerEvent.ToggleQueue)
        assertTrue(s.queueExpanded)
        s = s.reduce(ComposerEvent.EditQueued("q1"))
        assertEquals("Also cover the logout path", s.draft.text)
        // Prompts with attachments cannot be edited back into the draft.
        assertEquals(s.draft, s.reduce(ComposerEvent.EditQueued("q3")).draft)
        s = s.reduce(ComposerEvent.OpenAddSheet).reduce(ComposerEvent.InsertTrigger("/"))
        assertNull(s.sheet)
        assertTrue(s.draft.text.endsWith("/"))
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
        assertFalse(base.copy(launching = true).canLaunch)
        val ws = base.workspace!!
        assertFalse(base.copy(workspace = ws.copy(mode = WorkspaceMode.Existing)).canLaunch)
        assertTrue(base.copy(workspace = ws.copy(mode = WorkspaceMode.Existing, worktree = "feat-x")).canLaunch)
        assertFalse(base.copy(workspace = ws.copy(mode = WorkspaceMode.New, baseBranch = null)).canLaunch)
        assertTrue(base.copy(workspace = null).canLaunch)
        assertEquals("What should we do in webapp-16bf?", base.heroText)
        assertEquals("What should we do?", ComposerFakes.launcherQuick.heroText)
    }

    @Test
    fun launcherReducerSkipsDisabledWorkspaceModes() {
        val s = ComposerFakes.launcherWorkspace
        assertEquals(s, s.reduce(LauncherEvent.PickWorkspace(WorkspaceMode.Existing)))
        val next = s.reduce(LauncherEvent.PickWorkspace(WorkspaceMode.New))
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
