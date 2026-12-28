package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.domain.InstallCardReview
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
    fun allowOnceIsPrimaryAndAlwaysAndRejectStandBesideIt() {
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
        assertEquals(RejectAction(null, "Reject"), layout.reject)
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
    fun theLineUnderTheQuestionSaysWhereAndWhoWhenItIsASubagent() {
        assertEquals("in troupe-web", askingLine(ComposerFakes.approval.permission!!, "troupe-web"))
        assertNull(askingLine(ComposerFakes.approval.permission!!, project = null))
        val subagent = ComposerFakes.composerPermissionSubagent.permission!!
        assertEquals("Codex sub-agent asks, in troupe-web", askingLine(subagent, "troupe-web"))
        assertEquals("Codex sub-agent asks", askingLine(subagent, project = null))
    }

    @Test
    fun wordsUnderARequestAreSentAndNotQueuedAndAnEmptyFieldStillStops() {
        val typed = ComposerDraft("Only check the pages I changed")
        listOf(ComposerFakes.approval, ComposerFakes.question, ComposerFakes.elicitationForm, ComposerFakes.install).forEach {
            assertEquals(SendMode.Stop, it.sendMode)
            assertEquals(SendMode.Send, it.copy(draft = typed).sendMode)
            assertEquals(SendMode.Sending, it.copy(draft = typed, sending = true).sendMode)
            assertFalse("Send is the only one that shows", it.copy(draft = typed, canSteer = true).offersSteer)
        }
        assertTrue(ComposerFakes.working.copy(draft = typed, canSteer = true).offersSteer)
        assertTrue(ComposerEvent.Send.sendsDraft && ComposerEvent.Steer.sendsDraft)
        assertFalse(ComposerEvent.Stop.sendsDraft)
        assertEquals("Or tell it what to do instead", ComposerFakes.install.placeholder)
    }

    private fun InstallAsk.type(field: String, value: String) = reduce(InstallEvent.Type(field, value))

    @Test
    fun anInstallIsReviewedWithItsFieldsBeforeItCanBeApproved() {
        val ask = ComposerFakes.installFields.install!!
        assertEquals("the password is asked for later", setOf("url"), ask.reduce(InstallEvent.Review).missing)
        assertNull(ask.reduce(InstallEvent.Review).step)
        val sent = ask.type("url", "postgres://db").reduce(InstallEvent.Review)
        assertEquals(InstallAnswer.Review(sent.values), sent.answer)
        assertEquals("one answer at a time", InstallStep.Reviewing, sent.reduce(InstallEvent.Decline).step)
        val reviewed = sent.of(ask.card.copy(review = InstallCardReview(ComposerFakes.installProgram.install!!.card.review!!.view, "plan", "digest")))
        assertNull("the review ends the wait", reviewed.step)
        assertEquals("docker", reviewed.review?.command)
        assertEquals(setOf("password"), reviewed.reduce(InstallEvent.Install).missing)
        val filled = reviewed.type("password", "hunter2")
        assertEquals("a secret changes nothing in the review", "docker", filled.review?.command)
        assertEquals(InstallAnswer.Approve(filled.values), filled.reduce(InstallEvent.Install).answer)
        val changed = filled.type("url", "postgres://other")
        assertNull("another address needs another review", changed.review)
        assertNull(changed.reduce(InstallEvent.Install).step)
        val again = changed.reduce(InstallEvent.Review)
        assertNull("the review of the first address is not shown for the other one", again.review)
        assertNull("also when no new one came", again.copy(step = null, failure = "Try again.").review)
        assertNull(again.of(again.card.copy(error = "It did not answer.")).review)
        assertEquals("docker", again.of(again.card.copy(review = again.card.review!!.copy(planId = "plan-2"))).review?.command)
        assertFalse(InstallEvent.Type("password", "hunter2").toString().contains("hunter2"))
        assertFalse(filled.toString().contains("hunter2"))
    }

    @Test
    fun theComputersSentenceOnTheCardShowsUntilTheNextAnswer() {
        val ask = ComposerFakes.installProgram.install!!
        assertEquals("The review expired. Read it again, then choose Install.", ask.problem)
        assertEquals("docker", ask.review?.command)
        assertEquals("That was too soon.", ask.copy(failure = "That was too soon.").problem)
    }

    @Test
    fun theOutcomeOfAnInstallIsPutAwayByItsOwnButtonOnly() {
        assertNull(ComposerFakes.installDone.reduce(ComposerEvent.CloseOutcome("install-linear")).installOutcome)
        assertEquals("Linear is added", ComposerFakes.installDone.reduce(ComposerEvent.CloseOutcome("another")).installOutcome?.title)
        assertFalse("it is over, so the chat does not need you", ComposerFakes.installDone.asks)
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
    }

    @Test
    fun whatCannotBeTheAnswerIsQueuedAndTheButtonSaysSo() {
        val words = ComposerDraft("Keep both")
        val files = MenuFakes.attachments.draft.attachments
        val asks = ComposerFakes.question
        assertEquals("words are the answer", SendMode.Send, asks.copy(draft = words).sendMode)
        assertEquals("words with a file", SendMode.Queue, asks.copy(draft = words.copy(attachments = files)).sendMode)
        val choices = asks.copy(question = asks.question!!.let { q -> q.copy(steps = q.steps.map { it.copy(allowFreeText = false) }) })
        assertEquals("a question with choices only", SendMode.Queue, choices.copy(draft = words).sendMode)
        assertEquals("Queue a message", choices.placeholder)
        assertEquals("nothing runs, so it goes out now", SendMode.Send, choices.copy(busy = false, draft = words).sendMode)
        assertEquals("a no and then the message", SendMode.Send, ComposerFakes.approval.copy(draft = words.copy(attachments = files)).sendMode)
        assertFalse("the turn stands still", choices.copy(draft = words, canSteer = true).offersSteer)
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
