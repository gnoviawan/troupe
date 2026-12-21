package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.QuestionOption
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.feature.chat.composer.QuestionEvent
import dev.usetroupe.android.feature.chat.composer.QuestionOption as UiQuestionOption
import dev.usetroupe.android.feature.chat.composer.answers
import dev.usetroupe.android.feature.chat.composer.reduce
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** An agent question maps onto the composer's question panel, and a pick there gives back the wire values. */
class QuestionMappingTest {
    /** The fake agent's `[ASK:question]` (`ws-event.json` `question_request`). */
    private val card = QuestionCard(
        questionId = "q-fcb73ba4-6296-4998-b80e-4691d48d5994",
        sessionId = SessionId("sess-b9ac9edb"),
        agentId = AgentId("e57cf051-ca37-42f1-ba67-7be8bfeb93c0"),
        question = "Which test suite should run?",
        options = listOf(QuestionOption("unit", "Unit tests", "Fast, no network"), QuestionOption("e2e", "End-to-end tests")),
    )

    @Test
    fun aQuestionIsOneStepWithItsOptions() {
        val question = ChatMapping.question(card)

        assertEquals(card.questionId, question.requestId)
        assertEquals(0, question.index)
        val step = question.steps.single()
        assertEquals("Which test suite should run?", step.heading)
        assertEquals(
            listOf(UiQuestionOption("unit", "Unit tests", "Fast, no network"), UiQuestionOption("e2e", "End-to-end tests")),
            step.options,
        )
        assertFalse(step.multiSelect)
        assertFalse("the _session/question path offers no typed answer", step.allowFreeText)
        assertFalse(step.answered)
    }

    @Test
    fun pickingAnOptionAnswersWithItsValue() {
        val picked = ChatMapping.question(card).reduce(QuestionEvent.Pick("unit"))
        assertEquals(listOf("unit"), picked.steps.single().answers())
    }

    @Test
    fun anAskUserQuestionKeepsSeveralPicksAndATypedAnswer() {
        val question = ChatMapping.question(card.copy(multiSelect = true, allowFreeText = true))
            .reduce(QuestionEvent.Pick("unit"))
            .reduce(QuestionEvent.Pick("e2e"))
            .reduce(QuestionEvent.OtherTextChanged(" smoke "))
        val step = question.steps.single()
        assertTrue(step.multiSelect)
        assertTrue(step.allowFreeText)
        assertEquals(listOf("unit", "e2e", "smoke"), step.answers())
    }

    @Test
    fun aRecommendedLabelReachesThePanelAsTheAgentWroteIt() {
        val recommended = card.copy(options = listOf(QuestionOption("unit", "Unit tests (Recommended)")))
        assertEquals("Unit tests (Recommended)", ChatMapping.question(recommended).steps.single().options.single().label)
    }
}
