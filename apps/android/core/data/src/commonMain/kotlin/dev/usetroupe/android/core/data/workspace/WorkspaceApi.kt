package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.net.ws.HttpOutcome
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * The host's files, search and git routes for one project checkout. Every path is the host's
 * absolute path, except git file paths, which are relative to the repository root as `/git/status`
 * reports them.
 */
interface WorkspaceApi {
    suspend fun list(path: String): WorkspaceResult<List<FsEntry>>

    suspend fun read(path: String): WorkspaceResult<FileText>

    suspend fun write(path: String, content: String, precondition: WritePrecondition): WorkspaceResult<Unit>

    suspend fun mkdir(path: String): WorkspaceResult<Unit>

    suspend fun rename(from: String, to: String): WorkspaceResult<Unit>

    suspend fun copy(from: String, to: String): WorkspaceResult<Unit>

    suspend fun delete(path: String, recursive: Boolean): WorkspaceResult<Unit>

    suspend fun findFiles(root: String, query: String): WorkspaceResult<FileNameResults>

    suspend fun searchText(root: String, query: String): WorkspaceResult<TextResults>

    /** The agent skills installed for [projectRoot] plus the user's own; null lists the user's only. */
    suspend fun skills(projectRoot: String?): WorkspaceResult<List<AgentSkill>>

    suspend fun status(cwd: String): WorkspaceResult<List<GitStatusEntry>>

    suspend fun diffStat(cwd: String): WorkspaceResult<GitDiffStat>

    /** The raw unified diff of one file; an untracked file with no diff answers its text. */
    suspend fun diff(cwd: String, path: String, staged: Boolean): WorkspaceResult<String>

    suspend fun stage(cwd: String, path: String): WorkspaceResult<Unit>

    suspend fun unstage(cwd: String, path: String): WorkspaceResult<Unit>

    suspend fun commit(cwd: String, summary: String, description: String): WorkspaceResult<Unit>

    suspend fun commitContext(cwd: String): WorkspaceResult<GitCommitContext>

    suspend fun push(cwd: String): WorkspaceResult<Unit>

    /** Local and remote branch names (`git branch -a`), with no current-branch mark. */
    suspend fun branches(cwd: String): WorkspaceResult<List<String>>

    suspend fun switchBranch(cwd: String, name: String): WorkspaceResult<Unit>

    suspend fun createBranch(cwd: String, branch: String): WorkspaceResult<Unit>

    suspend fun log(cwd: String, limit: Int, allBranches: Boolean): WorkspaceResult<List<GitCommit>>

    suspend fun commitDetail(cwd: String, hash: String): WorkspaceResult<GitCommitDetail>

    suspend fun commitFileDiff(cwd: String, hash: String, path: String, oldPath: String?): WorkspaceResult<CommitFileDiff>
}

/**
 * [WorkspaceApi] over `http.invoke` ([WorkspaceHttp]). Every route here answers the host's
 * `IpcBody` envelope `{success, data?, error?, code?, receipt?}` (`src-tauri/src/web/fs_api.rs:45-79`;
 * `search_api.rs:77`, `git_diff_stat_api.rs:43`, `git_history_api.rs:58,124`), HTTP 200 even for
 * most failures; the auth gate answers 401/403 with the same envelope.
 *
 * Ledgered writes (`/fs/write`, `/fs/rename`, `/fs/copy`, `/git/commit`, `/git/create-branch`)
 * carry an `X-Command-Id` (`web/command_ledger/http.rs:89-110`; refused without one). An answer
 * that never arrived, or an `in_progress` receipt, is sent again with the same id, so the host
 * replays the first outcome instead of writing twice.
 */
class HttpWorkspaceApi(
    private val http: WorkspaceHttp,
    private val idFactory: () -> String = ::randomUuid,
) : WorkspaceApi {
    override suspend fun list(path: String) =
        get("/fs/ls", listOf("path" to path), ListSerializer(DirectoryEntryDto.serializer())) { entries ->
            entries.map { FsEntry(it.name, it.path, it.type == "directory", it.size, it.modifiedAt, it.ignored) }
        }

    override suspend fun read(path: String) =
        get("/fs/read", listOf("path" to path), FileContentDto.serializer()) { FileText(it.content, it.size, it.modifiedAt, it.contentHash) }

    override suspend fun write(path: String, content: String, precondition: WritePrecondition): WorkspaceResult<Unit> {
        val body = buildJsonObject {
            put("path", path)
            put("content", content)
            when (precondition) {
                WritePrecondition.None -> Unit
                WritePrecondition.Absent -> put("expected", "absent")
                is WritePrecondition.Matches -> put("expected", buildJsonObject { put("sha256", precondition.sha256) })
            }
        }
        return ledgered("/fs/write", body)
    }

    override suspend fun mkdir(path: String) = unit("/fs/mkdir", buildJsonObject { put("path", path) })

    override suspend fun rename(from: String, to: String) =
        ledgered("/fs/rename", buildJsonObject { put("from", from); put("to", to) })

    override suspend fun copy(from: String, to: String) =
        ledgered("/fs/copy", buildJsonObject { put("from", from); put("to", to) })

    override suspend fun delete(path: String, recursive: Boolean) =
        unit("/fs/delete", buildJsonObject { put("path", path); put("recursive", recursive) })

    override suspend fun findFiles(root: String, query: String): WorkspaceResult<FileNameResults> =
        get("/search/file-names", listOf("root" to root, "query" to query), FileNameSearchDto.serializer()) { dto ->
            FileNameResults(dto.files.map { FileNameHit(it.path, it.kind == "dir", it.ignored) }, dto.truncated)
        }

    /** `GET /skills?projectRoot=` (`web/skills_api.rs` `list`): a listing failure on the host answers an empty list. */
    override suspend fun skills(projectRoot: String?): WorkspaceResult<List<AgentSkill>> =
        get("/skills", listOfNotNull(projectRoot?.let { "projectRoot" to it }), ListSerializer(SkillDto.serializer())) { skills ->
            skills.map { AgentSkill(it.name, it.description, it.scope, it.path) }
        }

    override suspend fun searchText(root: String, query: String): WorkspaceResult<TextResults> {
        val body = buildJsonObject { put("scopeRoot", root); put("rootPath", root); put("query", query) }
        return post("/search/content", body, FileSearchDto.serializer()) { dto ->
            TextResults(
                dto.results.map { file -> TextFileHit(file.filePath, file.matches.map { TextMatch(it.lineNumber, it.lineText) }) },
                dto.truncated,
            )
        }
    }

    override suspend fun status(cwd: String) =
        post("/git/status", cwdBody(cwd), ListSerializer(GitStatusDto.serializer())) { entries ->
            entries.map { GitStatusEntry(it.path, statusOf(it.status), it.staged) }
        }

    override suspend fun diffStat(cwd: String) =
        post("/git/diff-stat", cwdBody(cwd), DiffStatDto.serializer()) { dto ->
            GitDiffStat(dto.added, dto.removed, dto.files.associate { it.path to LineCounts(it.added, it.removed) }, dto.root)
        }

    override suspend fun diff(cwd: String, path: String, staged: Boolean) =
        post("/git/diff", buildJsonObject { put("cwd", cwd); put("path", path); put("staged", staged) }, String.serializer()) { it }

    override suspend fun stage(cwd: String, path: String) = unit("/git/stage", pathBody(cwd, path))

    override suspend fun unstage(cwd: String, path: String) = unit("/git/unstage", pathBody(cwd, path))

    override suspend fun commit(cwd: String, summary: String, description: String) =
        ledgered("/git/commit", buildJsonObject { put("cwd", cwd); put("summary", summary); put("description", description) })

    override suspend fun commitContext(cwd: String) =
        post("/git/commit-context", cwdBody(cwd), CommitContextDto.serializer()) {
            GitCommitContext(it.branch, it.hasUpstream, it.ahead, it.behind, it.stagedCount, it.hasHead)
        }

    override suspend fun push(cwd: String) = unit("/git/push", cwdBody(cwd))

    override suspend fun branches(cwd: String) =
        get("/git/branch-list", listOf("cwd" to cwd), ListSerializer(String.serializer())) { it }

    override suspend fun switchBranch(cwd: String, name: String) =
        unit("/git/branch-switch", buildJsonObject { put("cwd", cwd); put("name", name) })

    override suspend fun createBranch(cwd: String, branch: String) =
        ledgered("/git/create-branch", buildJsonObject { put("cwd", cwd); put("branch", branch) })

    override suspend fun log(cwd: String, limit: Int, allBranches: Boolean) =
        post(
            "/git/log",
            buildJsonObject { put("cwd", cwd); put("limit", limit); put("all", allBranches) },
            ListSerializer(GitCommitDto.serializer()),
        ) { commits -> commits.map { GitCommit(it.hash, it.shortHash, it.parents, it.refs, it.author, it.date, it.subject) } }

    override suspend fun commitDetail(cwd: String, hash: String) =
        post("/git/commit-detail", buildJsonObject { put("cwd", cwd); put("hash", hash) }, CommitDetailDto.serializer()) { dto ->
            GitCommitDetail(
                dto.hash,
                dto.authorEmail,
                dto.message,
                dto.parents,
                dto.files.map { GitCommitFile(it.path, it.oldPath, it.status, it.added, it.removed) },
                dto.filesTruncated,
            )
        }

    override suspend fun commitFileDiff(cwd: String, hash: String, path: String, oldPath: String?) =
        post(
            "/git/commit-file-diff",
            buildJsonObject {
                put("cwd", cwd)
                put("hash", hash)
                put("path", path)
                if (oldPath != null) put("oldPath", oldPath)
            },
            CommitFileDiffDto.serializer(),
        ) { CommitFileDiff(it.diff, it.tooLarge) }

    // ---- envelope -------------------------------------------------------------------------

    private suspend fun <D, T> get(route: String, query: List<Pair<String, String?>>, data: KSerializer<D>, map: (D) -> T) =
        envelope(http.get(route, query), data, map)

    private suspend fun <D, T> post(route: String, body: JsonObject, data: KSerializer<D>, map: (D) -> T) =
        envelope(http.post(route, body.toString()), data, map)

    private suspend fun unit(route: String, body: JsonObject): WorkspaceResult<Unit> =
        envelope(http.post(route, body.toString()), JsonElement.serializer()) {}

    /**
     * A ledgered write. An answer that never arrived, or an `in_progress` receipt (the first run
     * is still going), is sent again with the same id; the host's ledger runs the write once
     * (`command_ledger/http.rs:183-218`).
     */
    private suspend fun ledgered(route: String, body: JsonObject): WorkspaceResult<Unit> {
        val id = idFactory()
        repeat(LEDGER_ATTEMPTS) {
            val outcome = http.post(route, body.toString(), commandId = id)
            val lost = (outcome is HttpOutcome.Unreachable && outcome.failure != RequestFailure.NotConnected) || inProgress(outcome)
            if (!lost) return envelope(outcome, JsonElement.serializer()) {}
        }
        return WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, UNREACHABLE_TEXT)
    }

    private fun inProgress(outcome: HttpOutcome): Boolean {
        if (outcome !is HttpOutcome.Response) return false
        val obj = runCatching { JSON.parseToJsonElement(outcome.body) as? JsonObject }.getOrNull() ?: return false
        return obj["receipt"]?.jsonPrimitive?.contentOrNull == "in_progress"
    }

    /** `IpcBody<D>`: `data` on success, `{error, code}` otherwise, on any status (every route here answers it). */
    private fun <D, T> envelope(outcome: HttpOutcome, data: KSerializer<D>, map: (D) -> T): WorkspaceResult<T> {
        val obj = when (val parsed = parse(outcome)) {
            is Parsed.Body -> parsed.json as? JsonObject ?: return malformed()
            is Parsed.Fail -> return parsed.failure
        }
        val success = obj["success"]?.jsonPrimitive?.booleanOrNull ?: return malformed()
        if (!success) return failure(obj, (outcome as HttpOutcome.Response).status)
        return runCatching { WorkspaceResult.Ok(map(JSON.decodeFromJsonElement(data, obj["data"] ?: JsonNull))) }
            .getOrElse { malformed() }
    }

    private sealed interface Parsed {
        data class Body(val json: JsonElement) : Parsed

        data class Fail(val failure: WorkspaceResult.Failed) : Parsed
    }

    private fun parse(outcome: HttpOutcome): Parsed = when (outcome) {
        is HttpOutcome.Unreachable -> Parsed.Fail(WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, UNREACHABLE_TEXT))
        is HttpOutcome.Refused -> Parsed.Fail(WorkspaceResult.Failed(outcome.code, outcome.message))
        is HttpOutcome.Response -> runCatching { Parsed.Body(JSON.parseToJsonElement(outcome.body)) }.getOrElse {
            // Axum's own rejections (415, 400, 422) answer plain text.
            Parsed.Fail(WorkspaceResult.Failed("HTTP_${outcome.status}", outcome.body.take(200).ifBlank { "HTTP ${outcome.status}" }))
        }
    }

    private fun failure(obj: JsonObject, status: Int): WorkspaceResult.Failed {
        val code = (obj["code"] as? JsonPrimitive)?.contentOrNull ?: "HTTP_$status"
        val message = (obj["error"] as? JsonPrimitive)?.contentOrNull ?: code
        return WorkspaceResult.Failed(code, message)
    }

    private fun malformed() = WorkspaceResult.Failed(WorkspaceCodes.MALFORMED, "The computer sent an answer this app could not read.")

    private fun cwdBody(cwd: String) = buildJsonObject { put("cwd", cwd) }

    private fun pathBody(cwd: String, path: String) = buildJsonObject { put("cwd", cwd); put("path", path) }

    private companion object {
        val JSON = Json {
            ignoreUnknownKeys = true
            coerceInputValues = true
            explicitNulls = false
        }
        const val LEDGER_ATTEMPTS = 3
        const val UNREACHABLE_TEXT = "The computer did not answer."

        fun statusOf(value: String): GitFileStatus = when (value) {
            "added" -> GitFileStatus.Added
            "deleted" -> GitFileStatus.Deleted
            "renamed" -> GitFileStatus.Renamed
            "untracked" -> GitFileStatus.Untracked
            else -> GitFileStatus.Modified
        }
    }
}

// ---- wire DTOs, camelCase as the host writes them ----------------------------------------

/** `fs_api.rs:86-97`. */
@Serializable
private data class DirectoryEntryDto(
    val name: String,
    val path: String,
    val type: String,
    val size: Long = 0,
    val modifiedAt: Long = 0,
    val ignored: Boolean = false,
)

/** `fs_api.rs:145-151`. */
@Serializable
private data class FileContentDto(val content: String, val size: Long = 0, val modifiedAt: Long = 0, val contentHash: String)

/** `search_api.rs:513-521`, `commands/search.rs:105-120`. */
@Serializable
private data class FileNameSearchDto(val files: List<FileNameHitDto> = emptyList(), val truncated: Boolean = false)

@Serializable
private data class FileNameHitDto(val path: String, val ignored: Boolean = false, val kind: String? = null)

/** `skills/mod.rs` `AgentSkillSummary`. */
@Serializable
private data class SkillDto(val name: String, val description: String = "", val scope: String = "", val path: String)

/** `commands/search.rs:15-36`. */
@Serializable
private data class FileSearchDto(val results: List<FileSearchResultDto> = emptyList(), val truncated: Boolean = false)

@Serializable
private data class FileSearchResultDto(val filePath: String, val matches: List<FileSearchMatchDto> = emptyList())

@Serializable
private data class FileSearchMatchDto(val lineNumber: Int, val lineText: String)

/** `trackers/git_tracker/types.rs:15-21`. */
@Serializable
private data class GitStatusDto(val path: String, val status: String, val staged: Boolean = false)

/** `trackers/git_tracker/diff_stat.rs:30-53`. */
@Serializable
private data class DiffStatDto(val added: Int = 0, val removed: Int = 0, val files: List<DiffStatFileDto> = emptyList(), val root: String = "")

@Serializable
private data class DiffStatFileDto(val path: String, val added: Int = 0, val removed: Int = 0)

/** `trackers/git_tracker/types.rs:70-89`. */
@Serializable
private data class CommitContextDto(
    val branch: String? = null,
    val hasUpstream: Boolean = false,
    val ahead: Int = 0,
    val behind: Int = 0,
    val stagedCount: Int = 0,
    val hasHead: Boolean = false,
)

/** `trackers/git_tracker/types.rs:28-45`. */
@Serializable
private data class GitCommitDto(
    val hash: String,
    val shortHash: String,
    val parents: List<String> = emptyList(),
    val refs: List<String> = emptyList(),
    val author: String = "",
    val date: String = "",
    val subject: String = "",
)

/** `trackers/git_tracker/commit_detail.rs:62-93`. */
@Serializable
private data class CommitDetailDto(
    val hash: String,
    val authorEmail: String = "",
    val message: String = "",
    val parents: List<String> = emptyList(),
    val files: List<CommitFileDto> = emptyList(),
    val filesTruncated: Boolean = false,
)

@Serializable
private data class CommitFileDto(
    val path: String,
    val oldPath: String? = null,
    val status: String = "M",
    val added: Int? = null,
    val removed: Int? = null,
)

/** `commit_detail.rs:95-104`. */
@Serializable
private data class CommitFileDiffDto(val diff: String = "", val tooLarge: Boolean = false)
