package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.domain.ModeReach
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** What the card of a plan reads out of its Markdown, and what its buttons answer (mockup `d-plan`). */
class PlanLogicTest {
    @Test
    fun theStepsAreTheLongestNumberedListWithoutItsMarks() {
        val plan = """
            # Upload limit
            Two ways were open:
            1. A window
            2. A bucket

            ## Steps
            1. **Add** a `bucket` per user
               - in `lib/bucket.ts`
            2. Return 429, see [the docs](https://example.com/429)
            3) Test it
        """.trimIndent()
        assertEquals(listOf("Add a bucket per user", "Return 429, see the docs", "Test it"), planSteps(plan))
    }

    @Test
    fun numberedHeadingsAreTheStepsAndTheListsUnderThemAreNot() {
        val plan = "## 1. Bucket\n1. a\n2. b\n3. c\n## Step 2: Config\n1. d"
        assertEquals(listOf("Bucket", "Config"), planSteps(plan))
    }

    @Test
    fun aPlanThatIsOnlyBulletsHasStepsAndATextHasNone() {
        assertEquals(listOf("Read it", "Fix it"), planSteps("# Plan\n- [ ] Read it\n- [x] Fix it"))
        assertEquals(emptyList<String>(), planSteps("I will read the route.\n\nThen I fix it.\n- one\n- two"))
        assertEquals("a script is not a list", emptyList<String>(), planSteps("Run this\n```\n1. a\n2. b\n```"))
        assertEquals(emptyList<String>(), planSteps(""))
    }

    // What the adapter of the coding agent used most sends in its version 0.120.1, by the modes a chat has.
    private val auto = PermissionChoice("exit-plan-auto", "Yes, and use auto mode", PermissionKind.AllowAlways)
    private val bypass = PermissionChoice("exit-plan-bypass", "Yes, and bypass permissions", PermissionKind.AllowAlways)
    private val edits = PermissionChoice("exit-plan-accept-edits", "Yes, auto-accept edits", PermissionKind.AllowAlways)
    private val ask = PermissionChoice("exit-plan-default", "Yes, manually approve edits", PermissionKind.AllowOnce)
    private val keep = PermissionChoice("reject", "No, keep planning", PermissionKind.RejectOnce)
    private val agent = "claude-acp"

    @Test
    fun startIsTheLeastTheAgentOffersWhateverComesFirst() {
        fun start(vararg free: PermissionChoice) = planAnswers(free.toList() + ask + keep, agent).start
        assertEquals(auto, start(auto, bypass))
        assertEquals("the chat was in bypass before it planned", auto, start(bypass, auto))
        assertEquals(auto, start(auto))
        assertEquals(edits, start(edits))
        assertEquals(edits, start(bypass, auto, edits))
        assertEquals("there is no other", bypass, start(bypass))
        assertEquals("an agent this app has no list of", auto, planAnswers(listOf(bypass, auto, ask, keep), "my-agent").start)
    }

    @Test
    fun anAnswerThatNeverAsksIsKnownByItsIdOrItsWords() {
        assertEquals(listOf(ModeReach.SelfReview, ModeReach.NeverAsks, ModeReach.Partly), listOf(auto, bypass, edits).map { it.reach(agent) })
        val worded = PermissionChoice("2", "Yes, and bypass permissions", PermissionKind.AllowAlways)
        assertEquals(ModeReach.NeverAsks, worded.reach(null))
        assertEquals(ModeReach.Partly, worded.copy(name = "Yes, auto-accept edits").reach(null))
        assertEquals("the same word is another mode there", ModeReach.NeverAsks, auto.reach("goose"))
    }

    @Test
    fun startKeepsTheConversationWhenAnotherAnswerDoes() {
        val clear = PermissionChoice("clear", "Yes, clear context and auto-accept edits", PermissionKind.AllowAlways)
        val answers = planAnswers(listOf(clear, edits, ask, keep), agent)
        assertEquals(edits, answers.start)
        assertEquals("what has no button here keeps its own name", listOf(clear), answers.others)
    }

    @Test
    fun askFirstIsOnlyAnAnswerThatAsks() {
        val all = planAnswers(listOf(auto, bypass, ask, keep), agent)
        assertEquals(ask, all.askFirst)
        assertEquals("reject", all.notYet.optionId)
        assertEquals(listOf(bypass), all.others)
        val none = planAnswers(listOf(auto, bypass, keep), agent)
        assertNull(none.askFirst)
        assertEquals(auto to listOf(bypass), none.start to none.others)
        val one = planAnswers(listOf(ask, keep), agent)
        assertEquals("with one way to go on that is Start", ask, one.start)
        assertNull(one.askFirst)
    }
}
