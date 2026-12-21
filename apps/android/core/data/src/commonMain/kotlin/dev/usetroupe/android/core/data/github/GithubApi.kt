package dev.usetroupe.android.core.data.github

import dev.usetroupe.android.core.data.workspace.IpcClient
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject

/**
 * The host's GitHub routes for one project checkout ([cwd] is the checkout's absolute path on the
 * host). Every call runs the computer's `gh` CLI; the phone never holds a GitHub token. The
 * repository slot is always `origin`.
 */
interface GithubApi {
    suspend fun context(cwd: String): WorkspaceResult<GithubContext>

    suspend fun items(cwd: String, filter: GithubListFilter, refresh: Boolean): WorkspaceResult<GithubList>

    suspend fun item(cwd: String, kind: GithubItemKind, number: Long, refresh: Boolean): WorkspaceResult<GithubItemDetail>

    suspend fun checks(cwd: String, number: Long, refresh: Boolean): WorkspaceResult<GithubChecks>

    suspend fun checkLog(cwd: String, jobId: Long): WorkspaceResult<GithubCheckLog>

    suspend fun repoMeta(cwd: String): WorkspaceResult<GithubRepoMeta>

    suspend fun merge(cwd: String, number: Long, action: GithubMergeAction): WorkspaceResult<Unit>

    suspend fun comment(cwd: String, kind: GithubItemKind, number: Long, body: String): WorkspaceResult<GithubComment>

    suspend fun setState(cwd: String, kind: GithubItemKind, number: Long, action: GithubStateAction): WorkspaceResult<Unit>
}

/**
 * [GithubApi] over `http.invoke`: `POST /github/<route>` with the request object as JSON
 * (`src-tauri/src/web/github_api.rs`, routes at `web/router/mod.rs:256-267`; `/github/` is an
 * `http.invoke` prefix, `crates/troupe-protocol/src/ws/http_bridge.rs:24-32`), answered with the
 * `IpcBody` envelope and the service's `GH_*` codes. Writes pass the host's remote-write guard
 * first (`github_api.rs:8-11`).
 */
class HttpGithubApi(http: WorkspaceHttp) : GithubApi {
    private val ipc = IpcClient(http)

    override suspend fun context(cwd: String) =
        ipc.post("/github/context", buildJsonObject { put("cwd", cwd) }, ContextDto.serializer()) { it.toModel() }

    override suspend fun items(cwd: String, filter: GithubListFilter, refresh: Boolean) =
        ipc.post(
            "/github/items",
            buildJsonObject {
                put("cwd", cwd)
                putJsonObject("filter") {
                    put("repo", ORIGIN)
                    put("kind", filter.kind.wire)
                    put("state", filter.state.wire)
                    put("search", filter.search)
                    putJsonArray("labels") { filter.labels.forEach { add(it) } }
                    put("labelMode", "any")
                    putJsonObject("assignee") {
                        when (val a = filter.assignee) {
                            GithubAssignee.Anyone -> put("kind", "anyone")
                            GithubAssignee.Me -> put("kind", "me")
                            GithubAssignee.Unassigned -> put("kind", "unassigned")
                            is GithubAssignee.User -> {
                                put("kind", "user")
                                put("login", a.login)
                            }
                        }
                    }
                    put("reviewRequested", filter.reviewRequested)
                    put("sort", "updated")
                }
                put("refresh", refresh)
            },
            ListResultDto.serializer(),
        ) { dto -> GithubList(dto.repo.toModel(), dto.items.map { it.toModel() }, dto.fetchedAt) }

    override suspend fun item(cwd: String, kind: GithubItemKind, number: Long, refresh: Boolean) =
        ipc.post(
            "/github/item",
            slot(cwd) {
                put("kind", kind.wire)
                put("number", number)
                put("refresh", refresh)
            },
            ItemDetailDto.serializer(),
        ) { it.toModel() }

    override suspend fun checks(cwd: String, number: Long, refresh: Boolean) =
        ipc.post(
            "/github/checks",
            slot(cwd) {
                put("number", number)
                put("refresh", refresh)
            },
            ChecksDto.serializer(),
        ) { dto -> GithubChecks(dto.headSha, rollupOf(dto.rollup), dto.checks.map { it.toModel() }, dto.fetchedAt) }

    override suspend fun checkLog(cwd: String, jobId: Long) =
        ipc.post("/github/check-log", slot(cwd) { put("jobId", jobId) }, CheckLogDto.serializer()) {
            GithubCheckLog(it.jobId, it.tail, it.truncated)
        }

    override suspend fun repoMeta(cwd: String) =
        ipc.post("/github/repo-meta", slot(cwd) { put("refresh", false) }, RepoMetaDto.serializer()) { dto ->
            GithubRepoMeta(dto.labels.map { GithubRepoLabel(it.name, it.color, it.description) }, dto.assignableUsers, dto.viewer)
        }

    override suspend fun merge(cwd: String, number: Long, action: GithubMergeAction) =
        ipc.unit(
            "/github/merge",
            slot(cwd) {
                put("number", number)
                putJsonObject("action") {
                    when (action) {
                        is GithubMergeAction.Merge -> {
                            put("kind", "merge")
                            put("method", action.method.wire)
                        }
                        is GithubMergeAction.EnableAutoMerge -> {
                            put("kind", "enable_auto_merge")
                            put("method", action.method.wire)
                        }
                        GithubMergeAction.DisableAutoMerge -> put("kind", "disable_auto_merge")
                    }
                }
            },
        )

    override suspend fun comment(cwd: String, kind: GithubItemKind, number: Long, body: String) =
        ipc.post(
            "/github/comment",
            slot(cwd) {
                put("kind", kind.wire)
                put("number", number)
                putJsonObject("target") { put("kind", "conversation") }
                put("body", body)
            },
            CommentResultDto.serializer(),
        ) { it.comment.toModel() }

    override suspend fun setState(cwd: String, kind: GithubItemKind, number: Long, action: GithubStateAction) =
        ipc.unit(
            "/github/item-state",
            slot(cwd) {
                put("kind", kind.wire)
                put("number", number)
                putJsonObject("action") {
                    when (action) {
                        is GithubStateAction.Close -> {
                            put("kind", "close")
                            put("reason", action.reason.wire)
                        }
                        GithubStateAction.Reopen -> put("kind", "reopen")
                    }
                }
            },
        )

    private fun slot(cwd: String, rest: JsonObjectBuilder.() -> Unit): JsonObject = buildJsonObject {
        put("cwd", cwd)
        put("repo", ORIGIN)
        rest()
    }

    private companion object {
        const val ORIGIN = "origin"
    }
}

// ---- wire DTOs (`src-tauri/src/github/types.rs`), camelCase, tagged unions read flat ---------

@Serializable
private data class RepoRefDto(val host: String, val owner: String, val name: String) {
    fun toModel() = GithubRepoRef(host, owner, name)
}

/** `GithubAuthStatus` (`types.rs:42-63`): `{state: cli_missing | unauthenticated | connected, …}`. */
@Serializable
private data class AuthDto(
    val state: String,
    val host: String = "",
    val loginCommand: String = "",
    val account: String = "",
    val tokenSource: String = "unknown",
    val missingScopes: List<String> = emptyList(),
    val fixCommands: List<String> = emptyList(),
)

/** `GithubRepoResolution` (`types.rs:65-72`): `{kind: not_github | resolved, origin?, upstream?}`. */
@Serializable
private data class RepoDto(val kind: String, val origin: RepoRefDto? = null, val upstream: RepoRefDto? = null)

@Serializable
private data class ContextDto(val auth: AuthDto, val repo: RepoDto) {
    fun toModel(): GithubContext {
        val auth = when (auth.state) {
            "connected" -> GithubAuth.Connected(auth.host, auth.account, auth.missingScopes, auth.fixCommands, auth.tokenSource == "env")
            "unauthenticated" -> GithubAuth.SignedOut(auth.host, auth.loginCommand)
            else -> GithubAuth.CliMissing
        }
        val origin = repo.origin
        val repo = if (repo.kind == "resolved" && origin != null) GithubRepo.Resolved(origin.toModel(), repo.upstream?.toModel()) else GithubRepo.NotGithub
        return GithubContext(auth, repo)
    }
}

@Serializable
private data class LabelDto(val name: String, val color: String = "")

/** `GithubListItem` (`types.rs:118-131`). */
@Serializable
private data class ListItemDto(
    val kind: String,
    val number: Long,
    val title: String,
    val state: String,
    val author: String = "",
    val labels: List<LabelDto> = emptyList(),
    val assignees: List<String> = emptyList(),
    val commentCount: Long = 0,
    val updatedAt: String = "",
    val url: String = "",
    val checks: String? = null,
) {
    fun toModel() = GithubListItem(
        kind = if (kind == "pr") GithubItemKind.Pr else GithubItemKind.Issue,
        number = number,
        title = title,
        state = when (state) {
            "closed" -> GithubItemState.Closed
            "merged" -> GithubItemState.Merged
            "draft" -> GithubItemState.Draft
            else -> GithubItemState.Open
        },
        author = author,
        labels = labels.map { GithubLabel(it.name, it.color) },
        assignees = assignees,
        commentCount = commentCount,
        updatedAt = updatedAt,
        url = url,
        checks = rollupOf(checks),
    )
}

@Serializable
private data class ListResultDto(val repo: RepoRefDto, val items: List<ListItemDto> = emptyList(), val fetchedAt: String = "")

/** `GithubComment` (`types.rs:247-257`). */
@Serializable
private data class CommentDto(
    val id: String,
    val author: String = "",
    val isBot: Boolean = false,
    val body: String = "",
    val createdAt: String = "",
    val url: String = "",
) {
    fun toModel() = GithubComment(id, author, isBot, body, createdAt, url)
}

@Serializable
private data class ReviewThreadDto(val id: String, val isResolved: Boolean = false)

/** `GithubPullDetail` (`types.rs:303-318`). */
@Serializable
private data class PullDto(
    val headRefName: String = "",
    val headSha: String = "",
    val baseRefName: String = "",
    val mergeable: String = "unknown",
    val mergeStateStatus: String = "UNKNOWN",
    val autoMergeEnabled: Boolean = false,
    val additions: Long = 0,
    val deletions: Long = 0,
    val changedFiles: Long = 0,
    val reviewThreads: List<ReviewThreadDto> = emptyList(),
) {
    fun toModel() = GithubPull(
        headRef = headRefName,
        headSha = headSha,
        baseRef = baseRefName,
        mergeable = when (mergeable) {
            "mergeable" -> GithubMergeable.Mergeable
            "conflicting" -> GithubMergeable.Conflicting
            else -> GithubMergeable.Unknown
        },
        mergeStateStatus = mergeStateStatus,
        autoMergeEnabled = autoMergeEnabled,
        additions = additions,
        deletions = deletions,
        changedFiles = changedFiles,
        unresolvedThreads = reviewThreads.count { !it.isResolved },
    )
}

/** `GithubItemDetail` (`types.rs:320-335`). */
@Serializable
private data class ItemDetailDto(
    val repo: RepoRefDto,
    val item: ListItemDto,
    val body: String = "",
    val createdAt: String = "",
    val comments: List<CommentDto> = emptyList(),
    val stateReason: String? = null,
    val pr: PullDto? = null,
    val fetchedAt: String = "",
) {
    fun toModel() = GithubItemDetail(
        repo = repo.toModel(),
        item = item.toModel(),
        body = body,
        createdAt = createdAt,
        comments = comments.map { it.toModel() },
        stateReason = when (stateReason) {
            "completed" -> GithubCloseReason.Completed
            "not_planned" -> GithubCloseReason.NotPlanned
            else -> null
        },
        pr = pr?.toModel(),
        fetchedAt = fetchedAt,
    )
}

/** `GithubCheck` (`types.rs:347-354`). */
@Serializable
private data class CheckDto(
    val name: String,
    val workflow: String? = null,
    val status: String,
    val detailsUrl: String? = null,
    val jobId: Long? = null,
) {
    fun toModel() = GithubCheck(
        name = name,
        workflow = workflow,
        status = when (status) {
            "success" -> GithubCheckStatus.Success
            "failure" -> GithubCheckStatus.Failure
            "skipped" -> GithubCheckStatus.Skipped
            "neutral" -> GithubCheckStatus.Neutral
            "cancelled" -> GithubCheckStatus.Cancelled
            else -> GithubCheckStatus.Pending
        },
        detailsUrl = detailsUrl,
        jobId = jobId,
    )
}

@Serializable
private data class ChecksDto(val headSha: String = "", val rollup: String? = null, val checks: List<CheckDto> = emptyList(), val fetchedAt: String = "")

@Serializable
private data class CheckLogDto(val jobId: Long, val tail: String = "", val truncated: Boolean = false)

@Serializable
private data class RepoLabelDto(val name: String, val color: String = "", val description: String? = null)

@Serializable
private data class RepoMetaDto(
    val labels: List<RepoLabelDto> = emptyList(),
    val assignableUsers: List<String> = emptyList(),
    val viewer: String = "",
)

@Serializable
private data class CommentResultDto(val comment: CommentDto)

private fun rollupOf(value: String?): GithubCheckRollup? = when (value) {
    "success" -> GithubCheckRollup.Success
    "failure" -> GithubCheckRollup.Failure
    "pending" -> GithubCheckRollup.Pending
    else -> null
}
