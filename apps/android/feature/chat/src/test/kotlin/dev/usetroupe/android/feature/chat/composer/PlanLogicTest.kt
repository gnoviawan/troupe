package dev.usetroupe.android.feature.chat.composer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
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

    @Test
    fun theCardShowsAllOfAPlanThatIsNothingButItsSteps() {
        val plan = "# Plan\n1. Read it\n2. Fix it"
        assertTrue(isOnlySteps(plan, planSteps(plan)))
        assertFalse(isOnlySteps("$plan\n\nNothing else changes.", planSteps(plan)))
    }

    private val edits = PermissionChoice("edits", "Yes, and auto-accept edits", PermissionKind.AllowAlways)
    private val ask = PermissionChoice("ask", "Yes, and manually approve edits", PermissionKind.AllowOnce)
    private val keep = PermissionChoice("keep", "No, keep planning", PermissionKind.RejectOnce)

    @Test
    fun startGoesOnWithoutAQuestionAndAskFirstAsks() {
        val all = planAnswers(listOf(edits, ask, keep))
        assertEquals(listOf(edits, ask), listOf(all.start, all.askFirst))
        assertEquals("keep", all.notYet.optionId)
        assertEquals(emptyList<PermissionChoice>(), all.others)
        val one = planAnswers(listOf(ask, keep))
        assertEquals("with one way to go on that is Start", ask, one.start)
        assertNull(one.askFirst)
        val clear = PermissionChoice("clear", "Yes, clear context", PermissionKind.AllowAlways)
        assertEquals("what has no button here keeps its own name", listOf(clear), planAnswers(listOf(edits, clear, ask, keep)).others)
    }
}
