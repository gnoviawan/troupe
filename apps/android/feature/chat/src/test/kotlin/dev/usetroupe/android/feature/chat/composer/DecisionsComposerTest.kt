package dev.usetroupe.android.feature.chat.composer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DecisionsComposerTest {
    private val reject = PermissionChoice("r", "Reject", PermissionKind.RejectOnce)
    private val rejectAlways = PermissionChoice("ra", "Always reject", PermissionKind.RejectAlways)
    private val always = PermissionChoice("a", "Always allow", PermissionKind.AllowAlways)
    private val once = PermissionChoice("o", "Allow once", PermissionKind.AllowOnce)
    private val other = PermissionChoice("x", "Explain", PermissionKind.Other)

    @Test
    fun allowOnceIsPrimaryAlwaysIsSecondaryAndRejectIsTheGhost() {
        val layout = decisionLayout(listOf(reject, always, once, other))
        assertEquals(once, layout.primary)
        assertEquals(always, layout.always)
        assertEquals(RejectAction("r", "Reject"), layout.reject)
        assertEquals(listOf(other), layout.quiet)
    }

    @Test
    fun withoutAllowOnceTheFirstAllowLeadsAndAnExtraRejectGoesQuiet() {
        val layout = decisionLayout(listOf(rejectAlways, reject, always))
        assertEquals(always, layout.primary)
        assertNull(layout.always)
        assertEquals("r", layout.reject.optionId)
        assertEquals(listOf(rejectAlways), layout.quiet)
    }

    @Test
    fun noRejectOptionMeansRejectCancelsTheRequest() {
        val layout = decisionLayout(listOf(once))
        assertEquals(RejectAction(null, "Deny"), layout.reject)
        assertTrue(layout.quiet.isEmpty())
        val none = decisionLayout(emptyList())
        assertNull(none.primary)
        assertNull(none.reject.optionId)
    }

    @Test
    fun alwaysAllowAsksToConfirmAndTheAnswerClosesTheConfirm() {
        assertTrue(always.needsConfirm())
        assertFalse(rejectAlways.needsConfirm())
        val asked = ComposerFakes.approval.reduce(ComposerEvent.AskAlways("perm-approval", "allow-always", "Always allow", "bun test"))
        assertEquals(ComposerSheet.ConfirmAlways("perm-approval", "allow-always", "Always allow", "bun test"), asked.sheet)
        assertNull(asked.reduce(ComposerEvent.RespondPermission("perm-approval", "allow-always")).sheet)
        assertNull(asked.reduce(ComposerEvent.CloseSheet).sheet)
    }

    @Test
    fun onlyASubagentRequestSaysWhoAsks() {
        assertNull(askingLine(ComposerFakes.approval.permission!!))
        assertEquals("Codex sub-agent asks", askingLine(ComposerFakes.composerPermissionSubagent.permission!!))
    }

    @Test
    fun placeholderSaysWhatASendWillDo() {
        assertEquals("Message Claude Code", ComposerFakes.working.copy(busy = false).placeholder)
        assertEquals("Queue a message", ComposerFakes.working.placeholder)
        assertEquals("Or tell it what to do instead", ComposerFakes.approval.placeholder)
    }

    @Test
    fun typingDuringATurnQueuesAndStopStaysReachable() {
        assertEquals(SendMode.Stop, ComposerFakes.working.sendMode)
        assertEquals(SendMode.Queue, ComposerFakes.queued.sendMode)
        assertEquals(SendMode.Send, ComposerFakes.queued.copy(busy = false).sendMode)
    }

    @Test
    fun editingAQueuedPromptMovesItIntoTheDraft() {
        val edited = ComposerFakes.queued.reduce(ComposerEvent.EditQueued("q1"))
        assertEquals("and check the mobile layout too\nAlso cover the logout path", edited.draft.text)
    }

    @Test
    fun skipOnALoneQuestionCancelsItElseItSkipsTheStep() {
        val lone = ComposerFakes.questionSingle.copy(steps = ComposerFakes.questionSingle.steps.map { it.copy(selected = emptySet()) })
        assertEquals(QuestionEvent.Cancel, lone.skipEvent())
        val stepper = ComposerFakes.question.question!!
        assertEquals(QuestionEvent.Skip, stepper.skipEvent())
        val onLast = stepper.reduce(QuestionEvent.Next)
        assertEquals(1, onLast.index)
        assertEquals(QuestionEvent.Skip, onLast.skipEvent())
        assertTrue(onLast.canAnswer())
        assertFalse(lone.canAnswer())
        assertFalse(stepper.copy(submitting = true).canAnswer())
    }

    @Test
    fun theStepperShowsOnlyForSeveralQuestions() {
        val q = ComposerFakes.question.question!!
        assertEquals("1 of 2", questionStepLabel(q))
        assertNull(questionStepLabel(ComposerFakes.questionSingle))
    }

    @Test
    fun viewOnlyCardFollowsTheRequest() {
        val available = viewOnlyCopy(ViewOnlyCard("Studio"))
        assertEquals("View only on this phone", available.title)
        assertEquals("Ask to make changes", available.action)
        assertTrue(available.actionPrimary)
        assertFalse(viewOnlyCopy(ViewOnlyCard("Studio", ChangesRequest.Asking)).actionEnabled)
        val requested = viewOnlyCopy(ViewOnlyCard("Studio", ChangesRequest.Requested("482913")))
        assertEquals("Waiting for Studio", requested.title)
        assertEquals("482 913", requested.code)
        assertNull(requested.action)
        val refused = viewOnlyCopy(ViewOnlyCard("Studio", ChangesRequest.Refused("Not now.")))
        assertEquals("Studio said no", refused.title)
        assertEquals("Ask again", refused.action)
        assertFalse(refused.actionPrimary)
        assertNull(viewOnlyCopy(ViewOnlyCard("Studio", ChangesRequest.Unavailable)).action)
        assertEquals("12-34", spacedCode("12-34"))
    }

    @Test
    fun aBrowserTicketAllowsForTheChatAndOffersNotNow() {
        val layout = decisionLayout(ComposerFakes.browserConsent.permission!!.options)
        assertEquals("allow_session", layout.primary?.optionId)
        assertEquals("allow_project", layout.always?.optionId)
        assertEquals("deny", layout.reject.optionId)
        assertFalse(permissionTapAllowed(shownAtMs = 0, nowMs = 600, guardMs = BROWSER_TICKET_GUARD_MS))
        assertTrue(permissionTapAllowed(shownAtMs = 0, nowMs = 750, guardMs = BROWSER_TICKET_GUARD_MS))
    }

    @Test
    fun ownWordsInTheComposerAnswerTheCurrentStep() {
        val stepper = ComposerFakes.question.question!!
        val first = stepper.answerInOwnWords("  Reuse the login footer  ")!!
        assertFalse("a step before the last moves on", first.submit)
        assertEquals(1, first.question.index)
        assertEquals("Reuse the login footer", first.question.steps[0].otherText)
        assertTrue("typing replaces a single pick", first.question.steps[0].selected.isEmpty())
        val lone = ComposerFakes.questionSingle.copy(steps = ComposerFakes.questionSingle.steps.map { it.copy(allowFreeText = true) })
        assertTrue(lone.answerInOwnWords("smoke only")!!.submit)
        assertNull("no free text: the Send stays a message", ComposerFakes.questionSingle.copy(steps = ComposerFakes.questionSingle.steps.map { it.copy(allowFreeText = false) }).answerInOwnWords("x"))
        assertNull(stepper.answerInOwnWords("   "))
    }

    @Test
    fun thePlaceholderFollowsWhatWaits() {
        assertEquals("Or type your own answer", ComposerFakes.question.placeholder)
        val files = MenuFakes.attachments.draft.attachments
        assertEquals("files are sent, not answered", "Queue a message", ComposerFakes.question.copy(busy = true, draft = ComposerDraft(attachments = files)).placeholder)
        assertEquals("Messages send when back online", ComposerFakes.reconnecting.placeholder)
    }

    @Test
    fun aProviderLimitIsAWarningWithANewChatElseDestructiveWithDetails() {
        val limit = turnErrorCopy(ComposerFakes.limitReached.notice as ComposerNotice.TurnError, "Claude Code")
        assertTrue(limit.limit)
        assertEquals("Claude Code limit reached", limit.title)
        assertEquals("New chat", limit.secondary)
        val failed = turnErrorCopy(ComposerFakes.turnFailed.notice as ComposerNotice.TurnError, "Claude Code")
        assertFalse(failed.limit)
        assertEquals("The agent stopped with an error", failed.title)
        assertEquals("Details", failed.secondary)
        assertNull(turnErrorCopy(ComposerNotice.TurnError("Boom"), "Claude Code").secondary)
    }
}
