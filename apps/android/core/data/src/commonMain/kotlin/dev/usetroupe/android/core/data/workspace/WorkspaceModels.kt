package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.model.WsErrorCode

/**
 * What one workspace route answered. [Failed.code] is the host's code (`IpcBody.code`,
 * `src-tauri/src/web/fs_api.rs:45-79`) or one of [WorkspaceCodes] for a request that never got
 * a route's answer.
 */
sealed interface WorkspaceResult<out T> {
    data class Ok<T>(val value: T) : WorkspaceResult<T>

    data class Failed(val code: String, val message: String) : WorkspaceResult<Nothing>
}

/** Codes the phone reads. Host codes are cited where they are minted. */
object WorkspaceCodes {
    /** `/fs/write` with a stale `expected.sha256`, or `/git/commit` after HEAD moved (`precondition.rs:145-157`). */
    const val PRECONDITION_FAILED = "PRECONDITION_FAILED"

    /** `/fs/read` over 1 MiB (`fs_api.rs:902-907`). */
    const val FILE_TOO_LARGE = "FILE_TOO_LARGE"

    /** `/fs/read` saw a control byte in the first 512 bytes (`fs_api.rs:916-922`). */
    const val BINARY_FILE = "BINARY_FILE"

    /** A view-only device on a write route (`web/router/gate.rs:265,353`). */
    const val READ_ONLY = "READ_ONLY"

    /** The write guard refused this peer (`fs_api.rs:253-414`, `git_api.rs:187-224`). */
    const val FORBIDDEN = "FORBIDDEN"

    /** A host older than this app refused to bridge the route (`src-tauri/src/web/router/http_bridge.rs:39`). */
    const val ROUTE_REFUSED = "HTTP_INVOKE_ROUTE_REFUSED"

    /** No answer reached the phone (socket closed, timed out, or not connected). */
    const val UNREACHABLE = "UNREACHABLE"

    /** The answer did not read as the route's JSON. */
    const val MALFORMED = "MALFORMED"
}

fun WorkspaceResult.Failed.isReadOnly(): Boolean =
    code == WorkspaceCodes.READ_ONLY || code == WorkspaceCodes.FORBIDDEN

/** A computer older than the app: it does not bridge the route, or has no `http.invoke` at all (v0.7.0). */
fun WorkspaceResult.Failed.isTooOld(): Boolean = isTooOld(code)

internal fun isTooOld(code: String): Boolean = code == WorkspaceCodes.ROUTE_REFUSED || code == WsErrorCode.NotImplemented.value

/** One `/fs/ls` entry (`fs_api.rs:86-97` `DirectoryEntry`). [path] is absolute on the host. */
data class FsEntry(
    val name: String,
    val path: String,
    val isDirectory: Boolean,
    val size: Long,
    /** Epoch ms. */
    val modifiedAt: Long,
    /** A build or VCS folder the host lists last and dims (`fs_api.rs:203-222`). */
    val ignored: Boolean = false,
)

/** `/fs/read` (`fs_api.rs:145-151` `FileContentDto`); [contentHash] is the lowercase hex sha256 of the bytes. */
data class FileText(val content: String, val size: Long, val modifiedAt: Long, val contentHash: String)

/** The `expected` precondition of `/fs/write` (`precondition.rs:46-76`). */
sealed interface WritePrecondition {
    /** Write whatever is there. */
    data object None : WritePrecondition

    /** Only if no file exists yet: a new file never replaces one. */
    data object Absent : WritePrecondition

    /** Only if the file still hashes to [sha256], the hash it was read with. */
    data class Matches(val sha256: String) : WritePrecondition
}

/** `/search/file-names` (`search_api.rs:513-521`); [path] is relative to the search root. */
data class FileNameHit(val path: String, val isDirectory: Boolean, val ignored: Boolean)

data class FileNameResults(val hits: List<FileNameHit>, val truncated: Boolean)

/**
 * An installed agent skill (`GET /skills?projectRoot=`, `src-tauri/src/skills/mod.rs`
 * `AgentSkillSummary`). [path] is the skill's `SKILL.md` on the host; a prompt cites it.
 */
data class AgentSkill(val name: String, val description: String, val scope: String, val path: String)

/** `/search/content` (`commands/search.rs:15-36`): at most 100 files and 30 lines each. */
data class TextMatch(val line: Int, val text: String)

data class TextFileHit(val path: String, val matches: List<TextMatch>)

data class TextResults(val files: List<TextFileHit>, val truncated: Boolean)

/** A `/git/status` status word (`trackers/git_tracker/commands.rs:147-200`). */
enum class GitFileStatus { Added, Modified, Deleted, Renamed, Untracked }

/**
 * One `/git/status` entry (`trackers/git_tracker/types.rs:15-21`). A file with staged and
 * unstaged edits comes as two entries. [path] is relative to the repository root.
 */
data class GitStatusEntry(val path: String, val status: GitFileStatus, val staged: Boolean)

/** `/git/diff-stat` (`trackers/git_tracker/diff_stat.rs:30-53`): working tree against HEAD, untracked included. */
data class GitDiffStat(val added: Int, val removed: Int, val files: Map<String, LineCounts>, val root: String)

data class LineCounts(val added: Int, val removed: Int)

/** `/git/commit-context` (`trackers/git_tracker/types.rs:70-89`). [branch] is null on a detached HEAD. */
data class GitCommitContext(
    val branch: String?,
    val hasUpstream: Boolean,
    val ahead: Int,
    val behind: Int,
    val stagedCount: Int,
    val hasHead: Boolean,
)

/** One `/git/log` commit (`trackers/git_tracker/types.rs:28-45`). [date] is strict ISO 8601 with an offset. */
data class GitCommit(
    val hash: String,
    val shortHash: String,
    val parents: List<String>,
    val refs: List<String>,
    val author: String,
    val date: String,
    val subject: String,
)

/** `/git/commit-detail` (`trackers/git_tracker/commit_detail.rs:62-93`). */
data class GitCommitDetail(
    val hash: String,
    val authorEmail: String,
    val message: String,
    val parents: List<String>,
    val files: List<GitCommitFile>,
    val filesTruncated: Boolean,
)

/** [status] is git's letter: A, M, D, R, C or T. Counts are null for a binary file. */
data class GitCommitFile(
    val path: String,
    val oldPath: String?,
    val status: String,
    val added: Int?,
    val removed: Int?,
)

/** `/git/commit-file-diff` (`commit_detail.rs:95-104`): over 2 MiB the diff is empty and [tooLarge]. */
data class CommitFileDiff(val diff: String, val tooLarge: Boolean)
