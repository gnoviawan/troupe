package dev.usetroupe.android.core.data.github

import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.HttpInvokeReply
import dev.usetroupe.android.core.model.HttpInvokeRequest
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import dev.usetroupe.android.core.net.ws.WsResult
import kotlin.io.encoding.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put

/**
 * The GitHub routes read from [GithubRecorded]: real host replies, recorded from the E2E server
 * fixture with its seeded `gh`. Request bodies are checked against `src-tauri/src/github/types.rs`.
 */
class HttpGithubApiTest {
    private class Host {
        val sent = mutableListOf<HttpInvokeRequest>()
        val replies = ArrayDeque<WsResult<HttpInvokeReply>>()

        fun answer(body: String, status: Int = 200) {
            replies.addLast(WsResult.Ok(HttpInvokeReply(status, mapOf("content-type" to "application/json"), Base64.encode(body.encodeToByteArray()))))
        }

        val http = WorkspaceHttp { request ->
            sent += request
            replies.removeFirst()
        }

        fun body(): JsonObject = Json.parseToJsonElement(Base64.decode(sent.last().bodyB64!!).decodeToString()).jsonObject
    }

    private val host = Host()
    private val api = HttpGithubApi(host.http)
    private val repo = GithubRepoRef("github.com", "troupe-e2e", "alpha-app")

    private fun <T> ok(result: WorkspaceResult<T>): T = (result as WorkspaceResult.Ok).value

    @Test
    fun contextReadsEachAuthStateAndTheRepo() = runTest {
        host.answer(GithubRecorded.CONTEXT_CONNECTED)
        val connected = ok(api.context("/w/alpha"))
        assertEquals("POST", host.sent.last().method)
        assertEquals("/github/context", host.sent.last().path)
        assertEquals(buildJsonObject { put("cwd", "/w/alpha") }, host.body())
        assertEquals(GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), tokenFromEnv = false), connected.auth)
        assertEquals(GithubRepo.Resolved(repo, null), connected.repo)

        host.answer(GithubRecorded.CONTEXT_SIGNED_OUT)
        assertEquals(GithubAuth.SignedOut("github.com", "gh auth login --hostname github.com"), ok(api.context("/w/alpha")).auth)

        host.answer(GithubRecorded.CONTEXT_NOT_GITHUB)
        assertEquals(GithubRepo.NotGithub, ok(api.context("/w/alpha")).repo)
    }

    @Test
    fun itemsSendsTheFullFilterAndReadsRows() = runTest {
        host.answer(GithubRecorded.ITEMS_OPEN_PRS)
        val list = ok(
            api.items(
                "/w/alpha",
                GithubListFilter(kind = GithubKindFilter.Pr, labels = listOf("bug"), assignee = GithubAssignee.User("dana")),
                refresh = true,
            ),
        )

        assertEquals("/github/items", host.sent.last().path)
        val filter = host.body()["filter"]!!.jsonObject
        assertEquals(JsonPrimitive("origin"), filter["repo"])
        assertEquals(JsonPrimitive("pr"), filter["kind"])
        assertEquals(JsonPrimitive("open"), filter["state"])
        assertEquals(buildJsonArray { add(JsonPrimitive("bug")) }, filter["labels"])
        assertEquals(JsonPrimitive("any"), filter["labelMode"])
        assertEquals(buildJsonObject { put("kind", "user"); put("login", "dana") }, filter["assignee"])
        assertEquals(JsonPrimitive(false), filter["reviewRequested"])
        assertEquals(JsonPrimitive("updated"), filter["sort"])
        assertEquals(JsonPrimitive(true), host.body()["refresh"])

        assertEquals(repo, list.repo)
        assertEquals(listOf(128L, 125L, 127L), list.items.map { it.number })
        val first = list.items[0]
        assertEquals(GithubItemKind.Pr, first.kind)
        assertEquals(GithubItemState.Open, first.state)
        assertEquals(listOf(GithubLabel("bug", "d73a4a")), first.labels)
        assertEquals(GithubCheckRollup.Failure, first.checks)
        assertEquals(GithubItemState.Draft, list.items[2].state)
        assertNull(list.items[2].checks)
    }

    @Test
    fun itemsReadsMergedAndClosedStates() = runTest {
        host.answer(GithubRecorded.ITEMS_MERGED_PRS)
        assertEquals(GithubItemState.Merged, ok(api.items("/w/alpha", GithubListFilter(kind = GithubKindFilter.Pr), false)).items.single().state)

        host.answer(GithubRecorded.ITEMS_CLOSED_ISSUES)
        val closed = ok(api.items("/w/alpha", GithubListFilter(kind = GithubKindFilter.Issue), false)).items.single()
        assertEquals(GithubItemKind.Issue, closed.kind)
        assertEquals(GithubItemState.Closed, closed.state)
    }

    @Test
    fun pullDetailCountsUnresolvedThreadsAndKeepsTheMergeState() = runTest {
        host.answer(GithubRecorded.ITEM_PR_128)
        val detail = ok(api.item("/w/alpha", GithubItemKind.Pr, 128, refresh = false))

        assertEquals("/github/item", host.sent.last().path)
        assertEquals(
            buildJsonObject {
                put("cwd", "/w/alpha")
                put("repo", "origin")
                put("kind", "pr")
                put("number", 128)
                put("refresh", false)
            },
            host.body(),
        )
        assertEquals("Fix the flaky login test", detail.item.title)
        assertEquals(1, detail.comments.size)
        val pr = detail.pr!!
        assertEquals("fix-login", pr.headRef)
        assertEquals("main", pr.baseRef)
        assertEquals(GithubMergeable.Mergeable, pr.mergeable)
        assertEquals("UNSTABLE", pr.mergeStateStatus)
        assertFalse(pr.autoMergeEnabled)
        assertEquals(Triple(13L, 1L, 4L), Triple(pr.additions, pr.deletions, pr.changedFiles))
        assertEquals(1, pr.unresolvedThreads)
    }

    @Test
    fun issueDetailHasNoPullAndKeepsCommentOrder() = runTest {
        host.answer(GithubRecorded.ITEM_ISSUE_131)
        val detail = ok(api.item("/w/alpha", GithubItemKind.Issue, 131, refresh = true))

        assertNull(detail.pr)
        assertNull(detail.stateReason)
        assertEquals(listOf("dk", "gn", "dana"), detail.comments.map { it.author })
        assertTrue(detail.body.startsWith("The e2e login test fails"))
    }

    @Test
    fun checksAndTheFailedJobLog() = runTest {
        host.answer(GithubRecorded.CHECKS_128)
        val checks = ok(api.checks("/w/alpha", 128, refresh = false))
        assertEquals("/github/checks", host.sent.last().path)
        assertEquals(GithubCheckRollup.Failure, checks.rollup)
        assertEquals(listOf("lint", "unit", "build", "e2e (chromium)"), checks.checks.map { it.name })
        val failed = checks.checks.single { it.status == GithubCheckStatus.Failure }
        assertEquals(41000001284L, failed.jobId)
        assertEquals("CI", failed.workflow)

        host.answer(GithubRecorded.CHECK_LOG_FAILED)
        val log = ok(api.checkLog("/w/alpha", 41000001284))
        assertEquals("/github/check-log", host.sent.last().path)
        assertEquals(JsonPrimitive(41000001284L), host.body()["jobId"])
        assertTrue(log.tail.contains("login › redirects after sign-in"))
        assertFalse(log.truncated)
    }

    @Test
    fun repoMetaReadsLabelsAndPeople() = runTest {
        host.answer(GithubRecorded.REPO_META)
        val meta = ok(api.repoMeta("/w/alpha"))
        assertEquals(listOf("bug", "documentation", "enhancement", "ui"), meta.labels.map { it.name })
        assertEquals(listOf("gn", "dana", "dk"), meta.assignableUsers)
        assertEquals("gn", meta.viewer)
    }

    @Test
    fun mergeSendsTheActionAndReadsTheRefusal() = runTest {
        host.answer(GithubRecorded.MERGE)
        assertEquals(WorkspaceResult.Ok(Unit), api.merge("/w/alpha", 125, GithubMergeAction.Merge(GithubMergeMethod.Squash)))
        assertEquals("/github/merge", host.sent.last().path)
        assertEquals(buildJsonObject { put("kind", "merge"); put("method", "squash") }, host.body()["action"])

        host.answer(GithubRecorded.MERGE)
        api.merge("/w/alpha", 128, GithubMergeAction.DisableAutoMerge)
        assertEquals(buildJsonObject { put("kind", "disable_auto_merge") }, host.body()["action"])

        host.answer(GithubRecorded.MERGE_REFUSED, status = 409)
        val refused = api.merge("/w/alpha", 128, GithubMergeAction.Merge(GithubMergeMethod.Squash)) as WorkspaceResult.Failed
        assertEquals(GithubCodes.NOT_MERGEABLE, refused.code)
        assertTrue(refused.message.contains("UNSTABLE"))
    }

    @Test
    fun commentTargetsTheConversation() = runTest {
        host.answer(GithubRecorded.COMMENT)
        val comment = ok(api.comment("/w/alpha", GithubItemKind.Issue, 131, "Fixed by #128."))
        assertEquals("/github/comment", host.sent.last().path)
        assertEquals(buildJsonObject { put("kind", "conversation") }, host.body()["target"])
        assertEquals(JsonPrimitive("Fixed by #128."), host.body()["body"])
        assertEquals("Fixed by #128.", comment.body)
        assertEquals("gn", comment.author)
    }

    @Test
    fun itemStateClosesWithAReasonAndReopens() = runTest {
        host.answer(GithubRecorded.ITEM_STATE)
        assertEquals(WorkspaceResult.Ok(Unit), api.setState("/w/alpha", GithubItemKind.Issue, 131, GithubStateAction.Close(GithubCloseReason.NotPlanned)))
        assertEquals("/github/item-state", host.sent.last().path)
        assertEquals(buildJsonObject { put("kind", "close"); put("reason", "not_planned") }, host.body()["action"])

        host.answer(GithubRecorded.ITEM_STATE)
        api.setState("/w/alpha", GithubItemKind.Issue, 131, GithubStateAction.Reopen)
        assertEquals(buildJsonObject { put("kind", "reopen") }, host.body()["action"])
    }

    @Test
    fun aMissingItemAnswersNotFound() = runTest {
        host.answer(GithubRecorded.ITEM_NOT_FOUND, status = 404)
        assertEquals(GithubCodes.NOT_FOUND, (api.item("/w/alpha", GithubItemKind.Issue, 999, false) as WorkspaceResult.Failed).code)
    }
}
