package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.FsEntry
import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.LineCounts
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.fakes.GitWorkspaceApi
import dev.usetroupe.android.feature.chat.files.FileBody
import dev.usetroupe.android.feature.projects.files.ChangeRowUi
import dev.usetroupe.android.feature.projects.files.GitAction
import dev.usetroupe.android.feature.projects.files.GitHelp
import dev.usetroupe.android.feature.projects.files.GitTrouble
import dev.usetroupe.android.feature.projects.files.GitWord
import dev.usetroupe.android.feature.projects.files.Tick
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FilesMappingTest {
    private val checkout = Checkout("h1", "p1", "alpha-app", "/w/alpha-app")

    @Test
    fun crumbsWalkFromTheProjectRoot() {
        assertEquals(
            listOf("alpha-app" to "/w/alpha-app", "src" to "/w/alpha-app/src", "ui" to "/w/alpha-app/src/ui"),
            FilesMapping.crumbs(checkout, "/w/alpha-app/src/ui").map { it.label to it.path },
        )
        assertEquals(listOf("alpha-app"), FilesMapping.crumbs(checkout, "/w/alpha-app").map { it.label })
    }

    @Test
    fun aDuplicateTakesTheFirstFreeCopyName() {
        assertEquals("README copy.md", FilesMapping.copyName("README.md", setOf("README.md")))
        assertEquals("README copy 2.md", FilesMapping.copyName("README.md", setOf("README.md", "README copy.md")))
        assertEquals("Makefile copy", FilesMapping.copyName("Makefile", emptySet()))
        assertEquals(".env copy", FilesMapping.copyName(".env", emptySet()))
    }

    @Test
    fun refsReadAsShortLabelsAndMarkHead() {
        val (labels, head) = FilesMapping.refs(listOf("HEAD -> refs/heads/main", "refs/remotes/origin/main", "refs/remotes/origin/HEAD", "tag: refs/tags/v1.0"))
        assertEquals(listOf("main", "origin/main", "v1.0"), labels)
        assertTrue(head)
        assertEquals(emptyList<String>() to false, FilesMapping.refs(emptyList()))
    }

    @Test
    fun branchesSplitLocalFromRemote() {
        val (local, remote) = FilesMapping.splitBranches(listOf("main", "feat/x", "origin", "origin/main", "origin/feat/x"))
        assertEquals(listOf("main", "feat/x"), local)
        assertEquals(2, remote)
    }

    private val main = GitCommitContext("main", hasUpstream = true, ahead = 0, behind = 0, stagedCount = 0, hasHead = true)
    private val oneFile = listOf(ChangeRowUi("a.ts", "a.ts", "", GitWord.Modified))

    private fun action(context: GitCommitContext?, rows: List<ChangeRowUi> = oneFile, message: String = "", hasRemote: Boolean = false) =
        FilesMapping.action(context, rows, message, hasRemote)

    @Test
    fun theOneButtonCommitsWhileThereIsSomethingToWrite() {
        assertEquals(GitAction.Commit(enabled = false), action(main))
        assertEquals(GitAction.Commit(enabled = true), action(main, message = "Edit"))
        assertEquals(GitAction.Commit(enabled = true), action(main.copy(ahead = 2), message = "Edit"))
        assertEquals("no file ticked", GitAction.Commit(enabled = false), action(main, listOf(oneFile.single().copy(tick = Tick.Out)), "Edit"))
        assertEquals("a detached HEAD commits, but has nothing to push", GitAction.Commit(enabled = false), action(main.copy(branch = null, ahead = 1)))
    }

    @Test
    fun theOneButtonPushesWhenNothingIsWritten() {
        assertEquals(GitAction.Push("Push 1", "Push 1 commit", true), action(main.copy(ahead = 1)))
        assertEquals(GitAction.Push("Push 3", "Push 3 commits", true), action(main.copy(ahead = 3), rows = emptyList()))
        assertNull("all is pushed", action(main, rows = emptyList()))
        assertNull("only behind", action(main.copy(behind = 2), rows = emptyList()))
    }

    @Test
    fun aBranchTheRemoteDoesNotHaveIsPublished() {
        val new = main.copy(branch = "feat/x", hasUpstream = false)
        assertEquals(GitAction.Push("Publish", "Publish feat/x", true), action(new, rows = emptyList()))
        assertEquals(GitAction.Push("Publish", "Publish feat/x", true), action(new, hasRemote = true))
        assertEquals("no remote is known", GitAction.Commit(enabled = false), action(new))
        assertNull("no commit yet", action(new.copy(hasHead = false), rows = emptyList()))
    }

    @Test
    fun theHeaderSaysWhereTheBranchIs() {
        assertEquals("main", FilesMapping.branchLine(main))
        assertEquals("main, 1 ahead", FilesMapping.branchLine(main.copy(ahead = 1)))
        assertEquals("main, 1 ahead, 2 behind", FilesMapping.branchLine(main.copy(ahead = 1, behind = 2)))
        assertEquals("detached HEAD", FilesMapping.branchLine(main.copy(branch = null)))
        assertNull(FilesMapping.branchLine(null))
    }

    @Test
    fun theFirstLineIsTheTitleAndTheRestTheDescription() {
        assertEquals("Add a toggle" to "", FilesMapping.splitMessage("  Add a toggle \n"))
        assertEquals("Add a toggle" to "It follows the system.\n\nSee #12.", FilesMapping.splitMessage("\nAdd a toggle\n\nIt follows the system.\n\nSee #12."))
        assertEquals("" to "", FilesMapping.splitMessage(" \n "))
    }

    private fun push(message: String) = FilesMapping.pushTrouble(WorkspaceResult.Failed("GIT_ERROR", message), "main", "Studio")

    @Test
    fun aRefusedPushSaysWhyAndHasTheButtonThatHelps() {
        assertEquals(
            GitTrouble("Origin has commits that main does not have. Pull them on Studio, then push again.", GitHelp.Terminal),
            push("To github.com:a/b.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs"),
        )
        assertEquals(
            GitTrouble("Studio is not signed in to the remote. Sign in there, then push again.", GitHelp.Terminal),
            push("fatal: Authentication failed for 'https://example.com/a/b.git/'"),
        )
        assertEquals(
            GitTrouble("This repository has no remote to push to. Add one on Studio.", GitHelp.Terminal),
            push("fatal: 'origin' does not appear to be a git repository"),
        )
        assertEquals(
            "a hook on the remote speaks for itself",
            GitTrouble("Couldn't push.\nremote: main is protected\n ! [remote rejected] main -> main (pre-receive hook declined)", GitHelp.Terminal),
            push("remote: main is protected\n\n ! [remote rejected] main -> main (pre-receive hook declined)"),
        )
        assertEquals(
            GitTrouble("The computer did not answer. Push again when it does."),
            FilesMapping.pushTrouble(WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer."), "main", FilesMapping.NO_NAME),
        )
    }

    private fun commit(message: String, code: String = "GIT_ERROR", path: String? = null) =
        FilesMapping.commitTrouble(CommitResult.Failed(WorkspaceResult.Failed(code, message), path), "Studio")

    @Test
    fun aRefusedCommitSaysWhy() {
        assertNull(FilesMapping.commitTrouble(CommitResult.Done, "Studio"))
        assertEquals("Files changed on Studio in the meantime. Check the ticks, then commit again.", FilesMapping.commitTrouble(CommitResult.Moved, "Studio")?.text)
        assertEquals(
            GitTrouble("a.ts has a merge conflict. Solve it on Studio first.", GitHelp.Terminal),
            FilesMapping.commitTrouble(CommitResult.Conflict("src/a.ts"), "Studio"),
        )
        assertEquals("lib could not be added. Leave it out, then commit again.", FilesMapping.commitTrouble(CommitResult.NotAdded("vendor/lib"), "Studio")?.text)
        assertEquals(
            "lib could not be added whole. Switch it to \"staged in part\", then commit again.",
            FilesMapping.commitTrouble(CommitResult.NotAdded("vendor/lib", partStaged = true), "Studio")?.text,
        )
        assertEquals("Studio is on no branch now, so nothing was committed.", FilesMapping.commitTrouble(CommitResult.OtherBranch(null), "Studio")?.text)
        assertEquals("Couldn't commit.\nlint failed\n  12:3 error", commit("lint failed\n\n  12:3 error\n")?.text)
        assertEquals("Couldn't add key.pem. Nothing was committed.\nrefused", commit("refused", code = "FORBIDDEN", path = "certs/key.pem")?.text)
        assertEquals(
            GitTrouble("Git on Studio does not know who you are. Set your name and email there, then commit again.", GitHelp.Terminal),
            commit("Author identity unknown\n\n*** Please tell me who you are.\n\nRun\n"),
        )
        assertEquals(
            "Some files have merge conflicts. Solve them on Studio first.",
            commit("error: Committing is not possible because you have unmerged files.\nhint: Fix them up")?.text,
        )
        assertEquals("Studio did not answer. Look at Git history before you commit again.", commit("", code = WorkspaceCodes.UNREACHABLE)?.text)
        assertEquals("Studio did not answer. Nothing was committed.", commit("", code = WorkspaceCodes.UNREACHABLE, path = "a.ts")?.text)
    }

    @Test
    fun anOlderComputerSaysWhatToDo() {
        assertEquals(
            "Studio runs an older Troupe. Update it to see its files here.",
            FilesMapping.unread(WorkspaceResult.Failed("not_implemented", "unknown request"), "Studio"),
        )
        assertEquals(FilesMapping.NOT_A_REPO, FilesMapping.unread(WorkspaceResult.Failed("GIT_ERROR", "fatal: not a git repository"), "Studio"))
    }

    @Test
    fun allFilesLeavesGitsOwnFolderOutAndKeepsTheOtherDotFiles() {
        fun entry(name: String, isDirectory: Boolean = true) = FsEntry(name, "/w/alpha-app/$name", isDirectory, size = 10, modifiedAt = 0)
        val entries = listOf(entry(".github"), entry("src"), entry(".env", isDirectory = false), entry(".gitignore", isDirectory = false), entry(".git").copy(ignored = true))
        assertEquals(listOf(".github", "src", ".env", ".gitignore"), FilesMapping.rows(checkout, entries, GitSnapshot(), 0).map { it.name })
        assertEquals("a worktree has a file there", emptyList<String>(), FilesMapping.rows(checkout, listOf(entry(".git", isDirectory = false)), GitSnapshot(), 0).map { it.name })
    }

    @Test
    fun aChangedFileSaysWhatIsInTheCommit() {
        val git = GitSnapshot(
            entries = GitWorkspaceApi.entries(listOf("MM web/a.ts", "A  web/ui/new.ts", " D web/old.css", "MD web/gone.ts", "?? web/icons/", "M  README.md")),
            stat = GitDiffStat(8, 2, mapOf("web/a.ts" to LineCounts(5, 2), "web/ui/new.ts" to LineCounts(3, 0)), "/w/alpha-app"),
        )
        val web = Checkout("h1", "p1", "web", "/w/alpha-app/web")
        assertEquals("web/", FilesMapping.prefix(web, git))
        val rows = FilesMapping.changeRows(web, git, emptyMap())
        assertEquals(
            listOf(
                ChangeRowUi("README.md", "README.md", "", GitWord.Modified, tick = Tick.In, canTick = false, note = "outside this project"),
                ChangeRowUi("web/a.ts", "a.ts", "web", GitWord.Modified, 5, 2, Tick.Part, canTick = true, canLeaveOut = false, note = "staged in part"),
                ChangeRowUi("web/gone.ts", "gone.ts", "web", GitWord.Deleted, tick = Tick.Part, canTick = false, note = "staged in part"),
                ChangeRowUi("web/icons/", "icons", "web", GitWord.Untracked, tick = Tick.Out, canTick = false, note = "its own repository"),
                ChangeRowUi("web/old.css", "old.css", "web", GitWord.Deleted, tick = Tick.Out),
                ChangeRowUi("web/ui/new.ts", "new.ts", "web/ui", GitWord.Added, 3, 0, Tick.In),
            ),
            rows,
        )
        assertEquals("what the commit takes of a.ts", true, FilesMapping.diffsStaged(rows[1], git))
        assertEquals(false, FilesMapping.diffsStaged(rows[4], git))
        assertEquals(true, FilesMapping.diffsStaged(rows[5], git))
    }

    @Test
    fun aRenamedFileSaysWhyItStaysIn() {
        val git = GitSnapshot(entries = GitWorkspaceApi.entries(listOf("R  old.ts -> new.ts", "RM a.ts -> b.ts")))
        val checkout = Checkout("host", "p", "alpha-app", "/w/alpha-app")
        assertEquals(
            listOf(
                Triple(Tick.Part, true, "staged in part"),
                Triple(Tick.In, false, "old and new name go in together"),
            ),
            FilesMapping.changeRows(checkout, git, emptyMap()).map { Triple(it.tick, it.canTick, it.note) },
        )
    }

    @Test
    fun theBodySaysWhyAFileCannotShow() {
        assertTrue((FilesMapping.body("a.md", WorkspaceResult.Ok("# a")) as FileBody.Text).markdown)
        val big = FilesMapping.body("a.log", WorkspaceResult.Failed(WorkspaceCodes.FILE_TOO_LARGE, "too large"))
        assertEquals("This file is too large to preview", (big as FileBody.Unsupported).headline)
        assertFalse("trying again does not make it smaller", big.canRetry)
        val lost = FilesMapping.body("a.log", WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer."))
        assertTrue((lost as FileBody.Unsupported).canRetry)
        assertEquals("kotlin", FilesMapping.language("A.kt"))
    }

    @Test
    fun theCommitBodyDropsTheLedgerTrailer() {
        assertEquals("", FilesMapping.commitBody("Edit README\n\nTermul-Command-Id: ef15"))
        assertEquals("Why it changed.", FilesMapping.commitBody("Edit README\n\nWhy it changed.\n\nTermul-Command-Id: ef15"))
        assertEquals("", FilesMapping.commitBody("Edit README"))
    }

    @Test
    fun aCommitSaysYesterdayAndNotItsHour() {
        val now = java.time.OffsetDateTime.parse("2026-12-20T12:00:00+00:00").toInstant().toEpochMilli()
        assertEquals("2h", FilesMapping.gitTime("2026-12-20T10:00:00+00:00", now, ZoneOffset.UTC, Locale.UK))
        assertEquals("Yesterday", FilesMapping.gitTime("2026-12-19T17:27:00+00:00", now, ZoneOffset.UTC, Locale.UK))
        assertEquals("Thu", FilesMapping.gitTime("2026-12-17T12:00:00+00:00", now, ZoneOffset.UTC, Locale.UK))
        assertEquals("", FilesMapping.gitTime("not a date", now))
    }
}
