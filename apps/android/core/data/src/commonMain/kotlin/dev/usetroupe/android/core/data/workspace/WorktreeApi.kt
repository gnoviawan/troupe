package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** One worktree of a project; [outside] the project's folder no chat may run in it. */
data class Worktree(val name: String, val branch: String, val path: String, val outside: Boolean = false)

/** Where a chat of a project can run. */
data class ProjectWorktrees(
    /** What the project's folder has checked out; null on a detached HEAD. */
    val currentBranch: String?,
    /** What a new worktree starts from unless the user picks another one; null on a detached HEAD without one. */
    val defaultBase: String?,
    /** The branches a new worktree can start from, the current one first. */
    val bases: List<String>,
    /** The project's other checkouts, without its own folder. */
    val worktrees: List<Worktree>,
)

/**
 * A project's branches and worktrees over `http.invoke` (`src-tauri/src/web/worktree_api.rs`), and
 * the worktree a new chat starts in, made as the desktop makes it (`prepare-launch-worktree.ts`).
 */
class WorktreeApi(private val http: WorkspaceHttp, private val idFactory: () -> String = ::randomUuid) {
    private val ipc = IpcClient(http)

    /** `NOT_A_GIT_REPO` when the folder is no repository. */
    suspend fun load(projectPath: String): WorkspaceResult<ProjectWorktrees> = coroutineScope {
        val branches = async { ipc.get("/worktree/branches", listOf("projectPath" to projectPath), ListSerializer(BranchDto.serializer())) { it } }
        val listed = async { ipc.post("/worktree/list", project(projectPath), ListSerializer(WorktreeDto.serializer())) { it } }
        when (val base = ipc.post("/worktree/resolve-base-branch", project(projectPath), BaseDto.serializer()) { it }) {
            is WorkspaceResult.Failed -> base
            is WorkspaceResult.Ok -> when (val local = branches.await()) {
                is WorkspaceResult.Failed -> local
                is WorkspaceResult.Ok -> WorkspaceResult.Ok(worktreesOf(projectPath, base.value, local.value, listed.await().orEmpty()))
            }
        }
    }

    /**
     * Makes a worktree on the new branch [branch] from [base]. A name that is taken gets one more
     * try with a suffix. The files `.worktree-include` names are copied after it, and a copy that
     * fails still leaves a worktree to work in. Asked again with the same [commandId] after no
     * answer, the computer answers with the worktree it made, under either name.
     */
    suspend fun create(projectPath: String, branch: String, base: String, commandId: String = idFactory()): WorkspaceResult<Worktree> {
        val first = add(projectPath, branch, base, commandId)
        val made = if (first is WorkspaceResult.Failed && first.code in TAKEN) {
            add(projectPath, "$branch-${if (PROPOSED.matches(branch)) "2" else commandId.take(4)}", base, "$commandId-2")
        } else {
            first
        }
        if (made is WorkspaceResult.Ok) {
            val paths = buildJsonObject { put("projectPath", projectPath); put("worktreePath", made.value.path) }
            // The computer skips the files that are there, so asking twice is safe.
            var copied = ipc.unit(COPY, paths)
            if ((copied as? WorkspaceResult.Failed)?.code == WorkspaceCodes.UNREACHABLE) copied = ipc.unit(COPY, paths)
            if (copied is WorkspaceResult.Failed) DataLog.warn("copy-include-files failed: ${copied.code}")
        }
        return made
    }

    private suspend fun add(projectPath: String, branch: String, base: String, commandId: String): WorkspaceResult<Worktree> {
        val body = buildJsonObject {
            put("projectPath", projectPath)
            put("name", branch.removePrefix(CHAT_PREFIX))
            put("branch", branch)
            put("isNewBranch", true)
            put("startRef", base)
        }
        return ipc.ledgered("/worktree/create", body, commandId, WorktreeDto.serializer()) { it.toWorktree() }
    }

    private fun project(path: String): JsonObject = buildJsonObject { put("projectPath", path) }

    @Serializable
    private data class BranchDto(val name: String, val isRemote: Boolean = false)

    @Serializable
    private data class WorktreeDto(val name: String, val branch: String, val path: String, val outsideProjectRoot: Boolean = false) {
        fun toWorktree() = Worktree(name, branch, path, outsideProjectRoot)
    }

    @Serializable
    private data class BaseDto(val defaultBase: String? = null, val currentBranch: String? = null)

    companion object {
        private const val COPY = "/worktree/copy-include-files"
        private const val CHAT_PREFIX = "chat/"
        private const val DETACHED = "HEAD"
        private val TAKEN = setOf("WORKTREE_EXISTS", "BRANCH_EXISTS", "BRANCH_ALREADY_HAS_WORKTREE")
        private val PROPOSED = Regex("chat/[0-9a-f]{8}")
        private val NOT_IN_A_BRANCH = Regex("[^A-Za-z0-9/_.-]+")

        /** The branch a new worktree gets when the user names none: `chat/` and the start of [id], a UUID. */
        fun proposedBranch(id: String = randomUuid()): String = CHAT_PREFIX + id.take(8)

        /** For one worktree to be made ([create]). */
        fun newCommandId(): String = randomUuid()

        /** [typed] as a branch name (`sanitizeBranchName`); empty when nothing of it can be one. */
        fun branchName(typed: String): String =
            typed.trim().replace(NOT_IN_A_BRANCH, "-").replace(Regex("-+"), "-").removePrefix("-").removeSuffix("-")

        private fun WorkspaceResult<List<WorktreeDto>>.orEmpty() = (this as? WorkspaceResult.Ok)?.value.orEmpty()

        private fun worktreesOf(projectPath: String, base: BaseDto, branches: List<BranchDto>, listed: List<WorktreeDto>): ProjectWorktrees {
            val start = base.defaultBase?.takeIf { it.isNotEmpty() && it != DETACHED }
            return ProjectWorktrees(
                currentBranch = base.currentBranch,
                defaultBase = start,
                bases = (listOfNotNull(base.currentBranch, start) + branches.filterNot { it.isRemote }.map { it.name }).distinct(),
                worktrees = listed.filter { folder(it.path) != folder(projectPath) }.map { it.toWorktree() },
            )
        }

        private fun folder(path: String) = path.replace('\\', '/').trimEnd('/')
    }
}
