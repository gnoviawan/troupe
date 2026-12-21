package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.files.FileBody
import org.junit.Assert.assertEquals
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

    @Test
    fun pushAndCommitButtonsFollowTheBranch() {
        val ctx = GitCommitContext("main", hasUpstream = true, ahead = 2, behind = 0, stagedCount = 1, hasHead = true)
        assertEquals("Push 2", FilesMapping.pushButton(ctx, busy = false, readOnly = false)?.label)
        assertEquals("Publish branch", FilesMapping.pushButton(ctx.copy(hasUpstream = false), busy = false, readOnly = false)?.label)
        assertNull("a detached HEAD has nothing to push", FilesMapping.pushButton(ctx.copy(branch = null), busy = false, readOnly = false))
        assertEquals("Up to date", FilesMapping.pushButton(ctx.copy(ahead = 0), busy = false, readOnly = false)?.label)
        assertEquals(false, FilesMapping.commitButton(ctx, stagedCount = 1, summary = " ", busy = false, readOnly = false).enabled)
        assertEquals(false, FilesMapping.commitButton(ctx, stagedCount = 1, summary = "x", busy = false, readOnly = true).enabled)
        assertEquals("Commit to main", FilesMapping.commitButton(ctx, stagedCount = 1, summary = "x", busy = false, readOnly = false).label)
        assertEquals("2 ahead of origin", FilesMapping.upstream(ctx))
    }

    @Test
    fun aRejectedPushPointsAtTheComputer() {
        assertTrue("Pull on the computer" in FilesMapping.pushFailure("! [rejected] main -> main (fetch first)"))
        assertTrue("not signed in" in FilesMapping.pushFailure("fatal: Authentication failed for 'https://x'"))
        assertTrue("no remote" in FilesMapping.pushFailure("fatal: No configured push destination."))
    }

    @Test
    fun theBodySaysWhyAFileCannotShow() {
        assertTrue((FilesMapping.body("a.md", WorkspaceResult.Ok("# a")) as FileBody.Text).markdown)
        val big = FilesMapping.body("a.log", WorkspaceResult.Failed(WorkspaceCodes.FILE_TOO_LARGE, "too large"))
        assertEquals("This file is too large to preview", (big as FileBody.Unsupported).headline)
        assertEquals("kotlin", FilesMapping.language("A.kt"))
    }

    @Test
    fun theCommitBodyDropsTheLedgerTrailer() {
        assertEquals("", FilesMapping.commitBody("Edit README\n\nTermul-Command-Id: ef15"))
        assertEquals("Why it changed.", FilesMapping.commitBody("Edit README\n\nWhy it changed.\n\nTermul-Command-Id: ef15"))
        assertEquals("", FilesMapping.commitBody("Edit README"))
    }

    @Test
    fun shortAgoReadsTheCommitDate() {
        val now = java.time.OffsetDateTime.parse("2026-12-20T12:00:00+00:00").toInstant().toEpochMilli()
        assertEquals("2h", FilesMapping.shortAgo("2026-12-20T10:00:00+00:00", now))
        assertEquals("3d", FilesMapping.shortAgo("2026-12-17T12:00:00+00:00", now))
        assertEquals("", FilesMapping.shortAgo("not a date", now))
    }
}
