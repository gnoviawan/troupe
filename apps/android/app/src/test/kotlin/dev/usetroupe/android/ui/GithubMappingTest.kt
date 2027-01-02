package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheck
import dev.usetroupe.android.core.data.github.GithubCheckLog
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubChecks
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubMergeable
import dev.usetroupe.android.core.data.github.GithubPull
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.github.LogTone
import dev.usetroupe.android.feature.projects.github.GithubSegment
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GithubMappingTest {
    private fun pr(status: String) = GithubPull("fix", "abc", "main", GithubMergeable.Mergeable, status, false, 1, 1, 1, 0)

    private fun checks(vararg statuses: Pair<String, GithubCheckStatus>) =
        GithubChecks("abc", null, statuses.map { (name, status) -> GithubCheck(name, "CI", status, null, null) }, "")

    @Test
    fun mergeReasonsFollowMergeStateStatus() {
        assertNull(GithubMapping.mergeReason(GithubItemState.Open, pr("CLEAN"), null))
        assertEquals("The branch has conflicts with its base branch.", GithubMapping.mergeReason(GithubItemState.Open, pr("DIRTY"), null))
        assertEquals("Merging is blocked by required reviews or checks.", GithubMapping.mergeReason(GithubItemState.Open, pr("BLOCKED"), null))
        assertEquals("Draft pull requests cannot be merged.", GithubMapping.mergeReason(GithubItemState.Draft, pr("CLEAN"), null))
        assertEquals(
            "2 checks are still running. Turn on auto-merge to merge when checks pass.",
            GithubMapping.mergeReason(GithubItemState.Open, pr("UNSTABLE"), checks("a" to GithubCheckStatus.Pending, "b" to GithubCheckStatus.Pending)),
        )
        assertEquals(
            "e2e failed. Fix it before merging.",
            GithubMapping.mergeReason(GithubItemState.Open, pr("UNSTABLE"), checks("e2e" to GithubCheckStatus.Failure)),
        )
        assertTrue(GithubMapping.canMerge(pr("CLEAN")))
        assertFalse(GithubMapping.canMerge(pr("UNSTABLE")))
        assertFalse(GithubMapping.canMerge(pr("BEHIND")))
    }

    @Test
    fun openPullRequestsAskForReviewAndMergedLists() {
        val roles = GithubMapping.queries(GithubSegment.Pulls, GithubChips()).map { it.role to it.filter }
        assertEquals(listOf(QueryRole.Open, QueryRole.Review, QueryRole.Recent), roles.map { it.first })
        assertTrue(roles[1].second.reviewRequested)
        assertEquals(GithubStateFilter.Merged, roles[2].second.state)
        val closed = GithubMapping.queries(GithubSegment.Pulls, GithubChips(prState = GithubStateFilter.Closed))
        assertEquals(listOf(QueryRole.Only), closed.map { it.role })
    }

    @Test
    fun theSignInUsesTheCommandOfTheComputer() {
        assertEquals("gh auth login --hostname ghe.example.com", GithubMapping.signInCommand(GithubAuth.SignedOut("ghe.example.com", "gh auth login --hostname ghe.example.com")))
        assertEquals("gh auth login", GithubMapping.signInCommand(GithubAuth.SignedOut("github.com", "")))
    }

    @Test
    fun aCommentNobodyAnsweredMayBeThereAlready() {
        assertEquals(
            "No answer came back. Look at the comments before you send it again.",
            GithubMapping.commentFailure(WorkspaceResult.Failed("UNREACHABLE", "timeout")),
        )
        assertEquals(
            "GitHub did not take the comment: Body is too long",
            GithubMapping.commentFailure(WorkspaceResult.Failed("GH_FAILED", "Body is too long")),
        )
    }

    @Test
    fun aLoginThatNeedsAFixSaysHow() {
        val notice = GithubMapping.loginNotice(GithubAuth.Connected("github.com", "gn", listOf("read:org"), listOf("gh auth refresh -s read:org"), false))
        assertEquals("Your login on github.com is missing the read:org scope. Run on the computer: gh auth refresh -s read:org", notice)
        assertNull(GithubMapping.loginNotice(GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), false)))
    }

    @Test
    fun logLinesDropTimestampsAndPickTheirInk() {
        val lines = GithubMapping.logLines(
            GithubCheckLog(
                1,
                "2026-12-21T10:00:00.1234567Z Running 42 tests\n✓ ok\n✘ login fails\nError: boom\n1 failed, 41 passed\nplain\n",
                false,
            ),
        )
        assertEquals(listOf("Running 42 tests", "✓ ok", "✘ login fails", "Error: boom", "1 failed, 41 passed", "plain"), lines.map { it.text })
        assertEquals(listOf(LogTone.Muted, LogTone.Passed, LogTone.FailedLine, LogTone.Error, LogTone.Error, LogTone.Plain), lines.map { it.tone })
    }

    @Test
    fun agesAreShortAndInitialsAreTwoLetters() {
        val now = 1_766_000_000_000L
        assertEquals("4m", GithubMapping.shortAge(java.time.Instant.ofEpochMilli(now - 4 * 60_000).toString(), now))
        assertEquals("", GithubMapping.shortAge("not a date", now))
        assertEquals("GN", GithubMapping.initials("gn"))
        assertEquals("DE", GithubMapping.initials("dependabot[bot]"))
    }
}
