package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.fakes.GitWorkspaceApi
import dev.usetroupe.android.feature.projects.files.Tick
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A commit holds exactly the ticked files, and nothing is ever lost. Git itself answers in every test. */
class TickedCommitTest {
    @get:Rule
    val temp = TemporaryFolder()

    private lateinit var git: GitWorkspaceApi

    /** Long enough for Git to see a rename in it. */
    private val lines = List(30) { "line $it of the button\n" }.joinToString("")

    @Before
    fun aRepositoryWithThreeFiles() {
        git = GitWorkspaceApi(temp.newFolder("alpha-app"))
        git.write("README.md", "one\ntwo\nthree\n")
        git.write("src/a.ts", "a\n")
        git.write("src/b.ts", "b\n")
        git.commitAll("Initial commit")
    }

    private fun shown() = CommitTicks.changes(GitWorkspaceApi.entries(git.porcelain()))

    private fun commit(
        ticks: Map<String, Tick> = emptyMap(),
        shown: List<FileChange> = shown(),
        prefix: String = "",
        project: File = File(git.repo, prefix),
        branch: String? = "main",
    ): CommitResult = runBlocking {
        val all = CommitTicks.ticks(shown, emptyMap()) { it.path.startsWith(prefix) } + ticks
        TickedCommit(git, project.path, prefix, branch).run(shown, all, "Change it", "")
    }

    @Test
    fun `only the ticked files are in the commit`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        git.write("src/new.ts", "new\n")
        git.remove("src/b.ts")

        assertEquals(CommitResult.Done, commit(mapOf("src/a.ts" to Tick.Out)))

        assertEquals(listOf("M README.md", "D src/b.ts", "A src/new.ts"), git.committed())
        assertEquals(listOf(" M src/a.ts"), git.porcelain())
        assertEquals("changed\n", File(git.repo, "src/a.ts").readText())
        assertEquals("Change it", git.git("log", "-1", "--format=%B").trim())
    }

    @Test
    fun `what is staged on the computer is what is committed`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        git.git("add", "src/a.ts")

        assertEquals(CommitResult.Done, commit())

        assertEquals(listOf("M src/a.ts"), git.committed())
        assertEquals(listOf(" M README.md"), git.porcelain())
        assertEquals("nothing to stage", listOf("commit"), git.writes)
    }

    @Test
    fun `a file staged in part commits that part and keeps the rest`() {
        git.write("README.md", "one\ntwo\nthree\nstaged\n")
        git.git("add", "README.md")
        git.write("README.md", "one\ntwo\nthree\nstaged\nnot staged\n")

        assertEquals(CommitResult.Done, commit())

        assertEquals("one\ntwo\nthree\nstaged", git.git("show", "HEAD:README.md"))
        assertEquals(listOf(" M README.md"), git.porcelain())
        assertEquals("one\ntwo\nthree\nstaged\nnot staged\n", File(git.repo, "README.md").readText())
    }

    @Test
    fun `the whole file goes in when the person says so`() {
        git.write("README.md", "staged\n")
        git.git("add", "README.md")
        git.write("README.md", "staged\nand the rest\n")

        assertEquals(CommitResult.Done, commit(mapOf("README.md" to Tick.In)))

        assertEquals("staged\nand the rest", git.git("show", "HEAD:README.md"))
        assertEquals(emptyList<String>(), git.porcelain())
    }

    @Test
    fun `a staged file that is left out goes back to not staged with its text`() {
        git.write("README.md", "changed\n")
        git.write("src/new.ts", "new\n")
        git.git("add", "-A")

        assertEquals(CommitResult.Done, commit(mapOf("src/new.ts" to Tick.Out)))

        assertEquals(listOf("M README.md"), git.committed())
        assertEquals(listOf("?? src/new.ts"), git.porcelain())
        assertEquals("new\n", File(git.repo, "src/new.ts").readText())
    }

    /** The person taps the box of [path], as far as the rules let them. */
    private fun commitWithout(path: String): CommitResult {
        val shown = shown()
        val tap = ChosenTick(shown.single { it.path == path }, Tick.Out)
        return commit(CommitTicks.ticks(shown, mapOf(path to tap)), shown)
    }

    @Test
    fun `a renamed file never loses its old name to another new file`() {
        git.write("Button.kt", lines)
        git.commitAll("Button")
        git.git("mv", "Button.kt", "PrimaryButton.kt")
        git.write("SecondaryButton.kt", lines + "one more\n")
        git.git("add", "-A")
        assertEquals(listOf("R  Button.kt -> PrimaryButton.kt", "A  SecondaryButton.kt"), git.porcelain())

        assertEquals(CommitResult.Done, commitWithout("PrimaryButton.kt"))

        assertEquals(listOf("D Button.kt", "A PrimaryButton.kt", "A SecondaryButton.kt"), git.committed())
        assertEquals(emptyList<String>(), git.porcelain())
    }

    @Test
    fun `two renamed files with the same text both go in whole`() {
        git.write("a/i.txt", "same\n")
        git.write("c/i.txt", "same\n")
        git.commitAll("Twins")
        File(git.repo, "b").mkdir()
        File(git.repo, "d").mkdir()
        git.git("mv", "a/i.txt", "b/i.txt")
        git.git("mv", "c/i.txt", "d/i.txt")
        assertEquals(listOf("R  a/i.txt -> b/i.txt", "R  c/i.txt -> d/i.txt"), git.porcelain())

        assertEquals(CommitResult.Done, commitWithout("b/i.txt"))

        assertEquals(listOf("D a/i.txt", "A b/i.txt", "D c/i.txt", "A d/i.txt"), git.committed())
        assertEquals(emptyList<String>(), git.porcelain())
    }

    @Test
    fun `a tracked file in an ignored folder goes in although git add complains`() {
        git.write("dist/a.js", "a\n")
        git.git("add", "-f", "dist/a.js")
        git.write(".gitignore", "dist/\n")
        git.commitAll("Built files")
        git.write("dist/a.js", "changed\n")

        assertEquals(CommitResult.Done, commit())

        assertEquals(listOf("M dist/a.js"), git.committed())
        assertEquals(emptyList<String>(), git.porcelain())
    }

    @Test
    fun `a renamed file goes in with both names`() {
        git.git("mv", "README.md", "GUIDE.md")
        assertEquals(CommitResult.Done, commit())
        assertEquals(listOf("A GUIDE.md", "D README.md"), git.committed())
    }

    @Test
    fun `the first commit of a repository`() {
        git = GitWorkspaceApi(temp.newFolder("fresh"))
        git.write("README.md", "hello\n")
        git.write("notes.md", "mine\n")
        git.git("add", "notes.md")

        assertEquals(CommitResult.Done, commit(mapOf("README.md" to Tick.In, "notes.md" to Tick.Out)))

        assertEquals(listOf("A README.md"), git.committed())
        assertEquals(listOf("?? notes.md"), git.porcelain())
    }

    @Test
    fun `a project in a folder of its repository`() {
        git.write("web/src/x.ts", "x\n")
        git.write("web/src/y.ts", "y\n")
        git.write("web/z.ts", "z\n")
        git.write("README.md", "outside\n")

        assertEquals(CommitResult.Done, commit(mapOf("web/z.ts" to Tick.Out), prefix = "web/"))

        assertEquals(listOf("A web/src/x.ts", "A web/src/y.ts"), git.committed())
        assertEquals(listOf("stage src", "commit"), git.writes)
        assertEquals(listOf(" M README.md", "?? web/z.ts"), git.porcelain())
    }

    @Test
    fun `a merge conflict is not called solved`() {
        git.git("checkout", "-q", "-b", "other")
        git.write("README.md", "theirs\n")
        git.commitAll("Theirs")
        git.git("checkout", "-q", "main")
        git.write("README.md", "ours\n")
        git.commitAll("Ours")
        git.run("merge", "other")
        assertEquals(listOf("UU README.md"), git.porcelain())

        assertEquals(CommitResult.Conflict("README.md"), commit(mapOf("README.md" to Tick.In)))
        assertEquals(CommitResult.Conflict("README.md"), commit())
        assertEquals(emptyList<String>(), git.writes)
        assertEquals(listOf("UU README.md"), git.porcelain())
    }

    @Test
    fun `something staged on the computer since the person looked stops it before it writes`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        val shown = shown()
        git.git("add", "src/a.ts")

        assertEquals(CommitResult.Moved, commit(mapOf("src/a.ts" to Tick.Out), shown))
        assertEquals(emptyList<String>(), git.writes)
        assertEquals(listOf(" M README.md", "M  src/a.ts"), git.porcelain())
    }

    @Test
    fun `a file staged on the computer halfway is not committed`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        git.before = 0 to { git.git("add", "src/a.ts") }

        assertEquals(CommitResult.Moved, commit(mapOf("src/a.ts" to Tick.Out)))
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
    }

    @Test
    fun `a file that appears since stays out`() {
        git.write("README.md", "changed\n")
        val shown = shown()
        git.write("src/late.ts", "late\n")

        assertEquals(CommitResult.Done, commit(shown = shown))
        assertEquals(listOf("M README.md"), git.committed())
        assertEquals(listOf("?? src/late.ts"), git.porcelain())
    }

    @Test
    fun `a file that appears in a folder while it is staged loses the tick nobody made`() {
        git.write("src/a.ts", "changed\n")
        git.write("src/b.ts", "changed\n")
        git.before = 0 to { git.write("src/late.ts", "late\n") }

        assertEquals(CommitResult.Moved, commit())
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
        assertEquals("the folder went in as one", "stage src", git.writes.first())
        assertEquals(listOf("M  src/a.ts", "M  src/b.ts", "?? src/late.ts"), git.porcelain())
    }

    @Test
    fun `a part somebody stages by hand meanwhile stays staged`() {
        git.write("src/a.ts", "changed\n")
        git.write("src/b.ts", "changed\n")
        git.write("web.ts", "web\n")
        git.before = 1 to {
            git.write("src/late.ts", "picked\n")
            git.git("add", "src/late.ts")
            git.write("src/late.ts", "picked\nnot yet\n")
        }

        assertEquals(CommitResult.Moved, commit())
        assertEquals(listOf("stage src", "stage web.ts"), git.writes)
        assertEquals("only the index has this", "picked\n", git.run("show", ":src/late.ts").out)
    }

    @Test
    fun `a file staged outside the project leaves its namesake inside alone`() {
        git.write("web/src/x.ts", "x\n")
        git.write("web/src/y.ts", "y\n")
        git.before = 0 to {
            git.write("src/x.ts", "outside\n")
            git.git("add", "src/x.ts")
        }

        assertEquals(CommitResult.Moved, commit(prefix = "web/"))
        assertEquals(listOf("A  src/x.ts", "A  web/src/x.ts", "A  web/src/y.ts"), git.porcelain())
    }

    @Test
    fun `a ticked file that got its old text back stops the commit`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        git.before = 0 to { git.write("src/a.ts", "a\n") }

        assertEquals(CommitResult.Moved, commit())
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
    }

    @Test
    fun `a ticked deletion that was undone stops the commit beside a rename too`() {
        git.write("Button.kt", lines)
        git.commitAll("Button")
        git.git("mv", "Button.kt", "PrimaryButton.kt")
        git.write("README.md", "changed\n")
        git.remove("src/a.ts")
        git.before = 0 to { git.write("src/a.ts", "a\n") }

        assertEquals(CommitResult.Moved, commit(mapOf("README.md" to Tick.In, "src/a.ts" to Tick.In)))
        assertEquals("Button", git.git("log", "-1", "--format=%s"))
    }

    @Test
    fun `a deletion nobody ticked does not go in behind a new file like it`() {
        git.write("src/Button.kt", lines)
        git.commitAll("Button")
        git.write("src/Copy.kt", lines)
        git.write("src/new.ts", "new\n")
        git.before = 0 to { git.remove("src/Button.kt") }

        assertEquals(CommitResult.Moved, commit())
        assertEquals("Button", git.git("log", "-1", "--format=%s"))
        assertEquals("the next look shows it", listOf("R  src/Button.kt -> src/Copy.kt", "A  src/new.ts"), git.porcelain())
        assertEquals(CommitResult.Done, commit())
    }

    @Test
    fun `a file moved without git goes in with both names`() {
        git.write("Button.kt", lines)
        git.commitAll("Button")
        git.remove("Button.kt")
        git.write("PrimaryButton.kt", lines)
        assertEquals(listOf(" D Button.kt", "?? PrimaryButton.kt"), git.porcelain())

        assertEquals(CommitResult.Done, commit())
        assertEquals(listOf("D Button.kt", "A PrimaryButton.kt"), git.committed())
    }

    @Test
    fun `names with spaces and accents go in`() {
        git.write("two words.txt", "x\n")
        git.write("café.txt", "x\n")
        git.write("left out.txt", "x\n")

        assertEquals(CommitResult.Done, commit(mapOf("left out.txt" to Tick.Out)))
        assertEquals(setOf("A two words.txt", "A café.txt"), git.committed().toSet())
        assertEquals(listOf("left out.txt"), shown().map { it.path })
    }

    @Test
    fun `a submodule with a conflict is not called solved`() {
        val lib = File(git.repo, "lib")
        fun inLib(vararg args: String) = git.run("-c", "user.name=Ada", "-c", "user.email=ada@example.com", "-c", "commit.gpgsign=false", *args, dir = lib)
        fun moveLib(from: String, text: String) {
            inLib("checkout", "-q", "--detach", from)
            File(lib, "x").writeText(text)
            inLib("commit", "-q", "-a", "-m", text)
            git.git("commit", "-q", "-a", "-m", "lib: $text")
        }
        git.git("init", "-q", lib.path)
        File(lib, "x").writeText("start")
        inLib("add", "x")
        inLib("commit", "-q", "-m", "start")
        val start = inLib("rev-parse", "HEAD").out.trim()
        git.git("add", "lib")
        git.git("commit", "-q", "-m", "Add lib")
        git.git("checkout", "-q", "-b", "other")
        moveLib(start, "theirs")
        git.git("checkout", "-q", "main")
        moveLib(start, "ours")
        git.run("merge", "other")
        assertEquals(listOf("UU lib"), git.porcelain())

        assertEquals(CommitResult.NotAdded("lib", partStaged = true), commit(mapOf("lib" to Tick.In)))
        assertEquals(emptyList<String>(), git.writes)
        assertEquals(listOf("UU lib"), git.porcelain())
    }

    @Test
    fun `a commit made on the computer meanwhile refuses ours`() {
        git.write("README.md", "changed\n")
        git.before = 1 to { git.git("update-ref", "HEAD", git.git("commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Someone else")) }

        assertEquals(CommitResult.Moved, commit())
        assertEquals("Someone else", git.git("log", "-1", "--format=%s"))
        assertEquals(listOf("M  README.md"), git.porcelain())
    }

    @Test
    fun `a branch switched on the computer stops it before it writes`() {
        git.write("README.md", "changed\n")
        git.git("switch", "-q", "-c", "feature")

        assertEquals(CommitResult.OtherBranch("feature"), commit())
        assertEquals(emptyList<String>(), git.writes)
        assertEquals(listOf(" M README.md"), git.porcelain())

        git.git("switch", "-q", "--detach")
        assertEquals(CommitResult.OtherBranch(null), commit())
        assertEquals(CommitResult.Done, commit(branch = null))
    }

    @Test
    fun `a branch switched halfway does not get the commit`() {
        git.write("README.md", "changed\n")
        git.before = 0 to { git.git("switch", "-q", "-c", "feature") }

        assertEquals(CommitResult.OtherBranch("feature"), commit())
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
    }

    @Test
    fun `stopped halfway nothing is committed and the next try commits the same files`() {
        git.write("README.md", "changed\n")
        git.write("src/a.ts", "changed\n")
        git.write("src/b.ts", "changed\n")
        git.git("add", "src/b.ts")
        val ticks = mapOf("README.md" to Tick.In, "src/a.ts" to Tick.In, "src/b.ts" to Tick.Out)

        git.failOn = "stage src/a.ts"
        val stopped = commit(ticks) as CommitResult.Failed
        assertEquals(WorkspaceCodes.UNREACHABLE to "src/a.ts", stopped.failure.code to stopped.path)
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
        assertEquals(listOf("M  README.md", " M src/a.ts", "M  src/b.ts"), git.porcelain())

        git.failOn = null
        assertEquals(CommitResult.Done, commit(ticks))
        assertEquals(listOf("M README.md", "M src/a.ts"), git.committed())
        assertEquals(listOf(" M src/b.ts"), git.porcelain())
    }

    @Test
    fun `a hook that refuses the commit is told in its words`() {
        git.write("README.md", "changed\n")
        File(git.repo, ".git/hooks/pre-commit").apply {
            parentFile.mkdirs()
            writeText("#!/bin/sh\necho 'lint failed' >&2\nexit 1\n")
            setExecutable(true)
        }
        val refused = commit() as CommitResult.Failed
        assertEquals("lint failed", refused.failure.message)
        assertEquals(null, refused.path)
        assertEquals("Initial commit", git.git("log", "-1", "--format=%s"))
    }

    @Test
    fun `two hundred files in one folder are one step`() {
        repeat(200) { git.write("gen/f$it.txt", "$it\n") }
        assertEquals(CommitResult.Done, commit())
        assertEquals(listOf("stage gen", "commit"), git.writes)
        assertEquals(200, git.committed().size)
        assertTrue(git.porcelain().isEmpty())
    }
}
