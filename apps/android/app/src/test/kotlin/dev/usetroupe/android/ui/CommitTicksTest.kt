package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.GitWorkspaceApi
import dev.usetroupe.android.feature.projects.files.Tick
import org.junit.Assert.assertEquals
import org.junit.Test

/** The tick rules against what `git status --porcelain` says. */
class CommitTicksTest {
    private fun changes(vararg porcelain: String) = CommitTicks.changes(GitWorkspaceApi.entries(porcelain.toList()))

    private fun ticks(vararg porcelain: String, chosen: Map<String, ChosenTick> = emptyMap()) = CommitTicks.ticks(changes(*porcelain), chosen)

    @Test
    fun `with nothing staged every file goes in`() {
        assertEquals(
            mapOf("README.md" to Tick.In, "old.css" to Tick.In, "src/new.ts" to Tick.In),
            ticks(" M README.md", " D old.css", "?? src/new.ts"),
        )
    }

    @Test
    fun `what is staged on the computer is the choice`() {
        assertEquals(
            mapOf("README.md" to Tick.Out, "a.ts" to Tick.In, "b.ts" to Tick.In, "c.ts" to Tick.In, "src/new.ts" to Tick.Out),
            ticks(" M README.md", "M  a.ts", "A  b.ts", "D  c.ts", "?? src/new.ts"),
        )
    }

    @Test
    fun `a file staged in part goes in as it is staged`() {
        assertEquals(mapOf("a.ts" to Tick.Part, "b.ts" to Tick.Out), ticks("MM a.ts", " M b.ts"))
    }

    @Test
    fun `a renamed file is one row by its new name and cannot be left out`() {
        assertEquals(mapOf("new.ts" to Tick.In), ticks("R  old.ts -> new.ts"))
        assertEquals(listOf(Tick.In), CommitTicks.choices(changes("R  old.ts -> new.ts").single()))
    }

    @Test
    fun `a tap never leaves out a file that is staged in part`() {
        fun choices(line: String) = CommitTicks.choices(changes(line).single())
        assertEquals(listOf(Tick.Part, Tick.In), choices("MM a.ts"))
        assertEquals(listOf(Tick.Part, Tick.In), choices("AM a.ts"))
        assertEquals(listOf(Tick.Part, Tick.In), choices("RM old.ts -> a.ts"))
        // The index has the only copy: nothing may be staged over it, nor taken out.
        assertEquals(listOf(Tick.Part), choices("AD a.ts"))
        assertEquals(listOf(Tick.Part), choices("MD a.ts"))
        assertEquals(listOf(Tick.In, Tick.Out), choices(" M a.ts"))
        assertEquals(listOf(Tick.In, Tick.Out), choices("M  a.ts"))
        assertEquals(listOf(Tick.In, Tick.Out), choices("?? a.ts"))
    }

    @Test
    fun `a file taken out of Git but kept on disk stays as the person left it`() {
        assertEquals(mapOf(".env" to Tick.Part), ticks("D  .env", "?? .env"))
        assertEquals(listOf(Tick.Part), CommitTicks.choices(changes("D  .env", "?? .env").single()))
    }

    @Test
    fun `a repository inside this one is never part of the commit`() {
        assertEquals(mapOf("README.md" to Tick.In, "vendor/icons/" to Tick.Out), ticks(" M README.md", "?? vendor/icons/"))
        assertEquals(listOf(Tick.Out), CommitTicks.choices(changes("?? vendor/icons/").single()))
    }

    @Test
    fun `a file outside the project folder goes in only when it is staged`() {
        val changes = changes("M  docs/a.md", " M docs/b.md", "?? web/c.ts")
        assertEquals(
            mapOf("docs/a.md" to Tick.In, "docs/b.md" to Tick.Out, "web/c.ts" to Tick.Out),
            CommitTicks.ticks(changes, emptyMap()) { it.path.startsWith("web/") },
        )
        assertEquals(listOf(Tick.In), CommitTicks.choices(changes[0], inFolder = false))
        assertEquals(listOf(Tick.Out), CommitTicks.choices(changes[1], inFolder = false))
    }

    private fun chosen(line: String, tick: Tick) = changes(line).single().let { mapOf(it.path to ChosenTick(it, tick)) }

    @Test
    fun `once the person chose a file that arrives starts unticked`() {
        val chosen = chosen(" M a.ts", Tick.In)
        assertEquals(mapOf("a.ts" to Tick.In, "b.ts" to Tick.Out, "new.ts" to Tick.Out), ticks(" M a.ts", " D b.ts", "?? new.ts", chosen = chosen))
    }

    @Test
    fun `an unticked file stays unticked until it is staged on the computer`() {
        val chosen = chosen(" M a.ts", Tick.Out)
        assertEquals(mapOf("a.ts" to Tick.Out), ticks(" M a.ts", chosen = chosen))
        assertEquals("deleted since", mapOf("a.ts" to Tick.Out), ticks(" D a.ts", chosen = chosen))
        assertEquals("staged since", mapOf("a.ts" to Tick.In), ticks("M  a.ts", chosen = chosen))
        assertEquals("staged in part since", mapOf("a.ts" to Tick.Part), ticks("MM a.ts", chosen = chosen))
    }

    @Test
    fun `a ticked file stays ticked until it is taken off the index on the computer`() {
        assertEquals(mapOf("a.ts" to Tick.In), ticks(" D a.ts", chosen = chosen(" M a.ts", Tick.In)))
        assertEquals("unstaged since", mapOf("a.ts" to Tick.Out), ticks(" M a.ts", chosen = chosen("M  a.ts", Tick.In)))
    }

    @Test
    fun `a folder is staged in one step only when all that changed in it goes in`() {
        val all = setOf("README.md", "src/a.ts", "src/ui/b.ts", "src/ui/c.ts", "docs/d.md")
        assertEquals(listOf("README.md", "docs/d.md", "src"), CommitTicks.stageSteps(all, all))
        assertEquals(listOf("README.md", "docs/d.md", "src/ui"), CommitTicks.stageSteps(all - "src/a.ts", all))
        assertEquals(listOf("src/a.ts", "src/ui/b.ts"), CommitTicks.stageSteps(setOf("src/a.ts", "src/ui/b.ts"), all))
        assertEquals("never the whole project", listOf("a.ts", "b.ts"), CommitTicks.stageSteps(setOf("a.ts", "b.ts"), setOf("a.ts", "b.ts")))
        assertEquals("two hundred files, one request", listOf("src"), List(200) { "src/f$it.ts" }.toSet().let { CommitTicks.stageSteps(it, it) })
    }

    @Test
    fun `a folder with a repository in it is staged file by file`() {
        assertEquals(
            listOf("vendor/a.ts", "vendor/b.ts"),
            CommitTicks.stageSteps(setOf("vendor/a.ts", "vendor/b.ts"), setOf("vendor/a.ts", "vendor/b.ts", "vendor/icons/")),
        )
    }
}
