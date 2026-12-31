package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.CommitFileDiff
import dev.usetroupe.android.core.data.workspace.FileNameHit
import dev.usetroupe.android.core.data.workspace.FileNameResults
import dev.usetroupe.android.core.data.workspace.FileText
import dev.usetroupe.android.core.data.workspace.FsEntry
import dev.usetroupe.android.core.data.workspace.GitCommit
import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.GitCommitDetail
import dev.usetroupe.android.core.data.workspace.GitCommitFile
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.core.data.workspace.LineCounts
import dev.usetroupe.android.core.data.workspace.TextFileHit
import dev.usetroupe.android.core.data.workspace.TextMatch
import dev.usetroupe.android.core.data.workspace.TextResults
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.WritePrecondition
import kotlinx.coroutines.CompletableDeferred

/**
 * An in-memory host checkout: files under [root], one git repository at [root] whose HEAD is the
 * last [commits] entry. Hashes are the content's hash code, enough for the precondition check.
 */
class FakeWorkspaceApi(
    val root: String = "/src/troupe-web",
    files: Map<String, String> = mapOf("README.md" to "# Alpha\n\nSee [the guide](docs/guide.md).\n", "docs/guide.md" to "# Guide\n"),
    var isRepo: Boolean = true,
) : WorkspaceApi {
    /** Working tree, keyed by path relative to [root]. */
    val disk = files.toMutableMap()
    val dirs = mutableSetOf<String>()
    private var head = files.toMap()
    private val index = mutableMapOf<String, String?>()
    val commits = mutableListOf(Commit("c0ffee0000000000000000000000000000000000", "Initial commit", head))
    var branch: String? = "main"
    val localBranches = mutableListOf("main")
    var hasUpstream = true
    var pushed = 0
    var readOnly = false
    var pushFailure: String? = null

    /** Set: `/git/commit` fails with it and commits nothing. */
    var commitFailure: WorkspaceResult.Failed? = null

    /** Set: every read of the folder and of Git fails with it, as when the computer is gone. */
    var readFailure: WorkspaceResult.Failed? = null

    /** Set: only `/git/diff-stat`, which names the repository's root, fails with it. */
    var diffStatFailure: WorkspaceResult.Failed? = null

    /** Holds the answer to a [status] read back. */
    var beforeStatus: suspend () -> Unit = {}

    /** Holds the answer to a [write] back. */
    var beforeWrite: suspend () -> Unit = {}
    var remoteBranches = listOf("origin", "origin/main")
    var behind = 0
    val writes = mutableListOf<Pair<String, WritePrecondition>>()

    data class Commit(val hash: String, val subject: String, val tree: Map<String, String>)

    fun hashOf(content: String) = content.hashCode().toString(16)

    /** Something else on the computer changes [rel] behind the editor's back. */
    fun changeOnDisk(rel: String, content: String) {
        disk[rel] = content
    }

    private fun rel(path: String) = path.removePrefix(root).trimStart('/')

    private fun abs(rel: String) = if (rel.isEmpty()) root else "$root/$rel"

    private fun refuseWrite(): WorkspaceResult.Failed? =
        if (readOnly) WorkspaceResult.Failed(WorkspaceCodes.READ_ONLY, "read only") else null

    private fun notRepo(): WorkspaceResult.Failed? =
        if (isRepo) null else WorkspaceResult.Failed("GIT_ERROR", "fatal: not a git repository")

    override suspend fun list(path: String): WorkspaceResult<List<FsEntry>> {
        readFailure?.let { return it }
        val dir = rel(path)
        val prefix = if (dir.isEmpty()) "" else "$dir/"
        val children = (disk.keys + dirs).filter { it.startsWith(prefix) && it != dir }.map { it.removePrefix(prefix).substringBefore('/') }.toSortedSet()
        return WorkspaceResult.Ok(
            children.map { name ->
                val childRel = prefix + name
                val isDir = childRel !in disk
                FsEntry(name, abs(childRel), isDir, disk[childRel]?.length?.toLong() ?: 0, 0)
            },
        )
    }

    override suspend fun read(path: String): WorkspaceResult<FileText> {
        val content = disk[rel(path)] ?: return WorkspaceResult.Failed("READ_ERROR", "No such file")
        if (content.startsWith("\u0000")) return WorkspaceResult.Failed(WorkspaceCodes.BINARY_FILE, "binary")
        return WorkspaceResult.Ok(FileText(content, content.length.toLong(), 0, hashOf(content)))
    }

    override suspend fun write(path: String, content: String, precondition: WritePrecondition): WorkspaceResult<Unit> {
        beforeWrite()
        refuseWrite()?.let { return it }
        writes += path to precondition
        val current = disk[rel(path)]
        val holds = when (precondition) {
            WritePrecondition.None -> true
            WritePrecondition.Absent -> current == null
            is WritePrecondition.Matches -> current != null && hashOf(current) == precondition.sha256
        }
        if (!holds) return WorkspaceResult.Failed(WorkspaceCodes.PRECONDITION_FAILED, "changed on disk")
        disk[rel(path)] = content
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun mkdir(path: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        dirs += rel(path)
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun rename(from: String, to: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        val content = disk.remove(rel(from)) ?: return WorkspaceResult.Failed("RENAME_ERROR", "missing")
        disk[rel(to)] = content
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun copy(from: String, to: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        disk[rel(to)] = disk[rel(from)] ?: return WorkspaceResult.Failed("COPY_ERROR", "missing")
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun delete(path: String, recursive: Boolean): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        val r = rel(path)
        disk.keys.removeAll { it == r || it.startsWith("$r/") }
        dirs.removeAll { it == r || it.startsWith("$r/") }
        return WorkspaceResult.Ok(Unit)
    }

    /** Set: the file search fails with it. */
    var searchFailure: WorkspaceResult.Failed? = null

    /** Each file search: the folder and the words. */
    val finds = mutableListOf<Pair<String, String>>()

    override suspend fun findFiles(root: String, query: String): WorkspaceResult<FileNameResults> {
        finds += root to query
        return searchFailure ?: WorkspaceResult.Ok(
            FileNameResults(disk.keys.filter { it.contains(query, ignoreCase = true) }.sorted().map { FileNameHit(it, false, false) }, false),
        )
    }

    /** The skills `/skills` lists; every query reads the same list. */
    var skillList: List<AgentSkill> = emptyList()

    /** Set: `/skills` fails with it. */
    var skillsFailure: WorkspaceResult.Failed? = null

    /** Holds the answer to a [skills] read back. */
    var beforeSkills: suspend () -> Unit = {}

    override suspend fun skills(projectRoot: String?): WorkspaceResult<List<AgentSkill>> {
        beforeSkills()
        return skillsFailure ?: WorkspaceResult.Ok(skillList)
    }

    override suspend fun searchText(root: String, query: String) = WorkspaceResult.Ok(
        TextResults(
            disk.entries.sortedBy { it.key }.mapNotNull { (path, content) ->
                val matches = content.lines().mapIndexedNotNull { i, line -> if (line.contains(query, ignoreCase = true)) TextMatch(i + 1, line) else null }
                if (matches.isEmpty()) null else TextFileHit(abs(path), matches)
            },
            false,
        ),
    )

    private fun staged(): Map<String, String?> = index.toMap()

    override suspend fun status(cwd: String): WorkspaceResult<List<GitStatusEntry>> {
        beforeStatus()
        (readFailure ?: notRepo())?.let { return it }
        val out = mutableListOf<GitStatusEntry>()
        for ((path, content) in staged()) {
            out += GitStatusEntry(path, if (content == null) GitFileStatus.Deleted else if (path in head) GitFileStatus.Modified else GitFileStatus.Added, staged = true)
        }
        val base = head + index.filterValues { it != null }.mapValues { it.value!! }
        for (path in (disk.keys + base.keys).toSortedSet()) {
            val now = disk[path]
            val was = if (path in index) index[path] else head[path]
            when {
                now == was -> Unit
                now == null -> out += GitStatusEntry(path, GitFileStatus.Deleted, staged = false)
                was == null -> out += GitStatusEntry(path, GitFileStatus.Untracked, staged = false)
                else -> out += GitStatusEntry(path, GitFileStatus.Modified, staged = false)
            }
        }
        return WorkspaceResult.Ok(out)
    }

    override suspend fun diffStat(cwd: String): WorkspaceResult<GitDiffStat> {
        (readFailure ?: diffStatFailure ?: notRepo())?.let { return it }
        val changed = (disk.keys + head.keys).filter { disk[it] != head[it] }
        val files = changed.associateWith { LineCounts(added = disk[it]?.lines()?.size ?: 0, removed = head[it]?.lines()?.size ?: 0) }
        return WorkspaceResult.Ok(GitDiffStat(files.values.sumOf { it.added }, files.values.sumOf { it.removed }, files, root))
    }

    override suspend fun diff(cwd: String, path: String, staged: Boolean): WorkspaceResult<String> {
        val old = head[path]?.lines().orEmpty()
        val new = (if (staged) index[path] else disk[path])?.lines().orEmpty()
        val body = old.map { "-$it" } + new.map { "+$it" }
        return WorkspaceResult.Ok("@@ -1,${old.size} +1,${new.size} @@\n" + body.joinToString("\n"))
    }

    override suspend fun stage(cwd: String, path: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        val paths = (disk.keys + head.keys).filter { it == path || it.startsWith("$path/") }
        for (p in paths) if (disk[p] == head[p]) index.remove(p) else index[p] = disk[p]
        return WorkspaceResult.Ok(Unit)
    }

    val discarded = mutableListOf<Pair<String, String>>()

    override suspend fun discard(cwd: String, path: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        discarded += cwd to path
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun unstage(cwd: String, path: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        index.remove(path)
        return WorkspaceResult.Ok(Unit)
    }

    /** What each commit was asked with: its title, its description, and the head it was for. */
    val commitCalls = mutableListOf<Triple<String, String, String?>>()

    override suspend fun commit(cwd: String, summary: String, description: String, expectedHead: String?): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        commitCalls += Triple(summary, description, expectedHead)
        commitFailure?.let { return it }
        if (expectedHead != null && expectedHead != commits.last().hash) return WorkspaceResult.Failed(WorkspaceCodes.PRECONDITION_FAILED, "HEAD moved")
        if (index.isEmpty()) return WorkspaceResult.Failed("GIT_ERROR", "nothing to commit")
        val tree = head.toMutableMap()
        index.forEach { (path, content) -> if (content == null) tree.remove(path) else tree[path] = content }
        head = tree
        index.clear()
        val hash = (commits.size.toString() + summary).hashCode().toUInt().toString(16).padStart(8, '0').repeat(5)
        commits += Commit(hash, summary, tree)
        return WorkspaceResult.Ok(Unit)
    }

    /** While it is set and open, the computer takes its time to say the branch. */
    var branchGate: CompletableDeferred<Unit>? = null

    override suspend fun commitContext(cwd: String): WorkspaceResult<GitCommitContext> {
        branchGate?.await()
        (readFailure ?: notRepo())?.let { return it }
        return WorkspaceResult.Ok(GitCommitContext(branch, hasUpstream, ahead = commits.size - 1 - pushed, behind = behind, stagedCount = index.size, hasHead = true))
    }

    override suspend fun push(cwd: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        pushFailure?.let { return WorkspaceResult.Failed("GIT_ERROR", it) }
        pushed = commits.size - 1
        hasUpstream = true
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun branches(cwd: String) = WorkspaceResult.Ok(localBranches + remoteBranches)

    override suspend fun switchBranch(cwd: String, name: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        branch = name
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun createBranch(cwd: String, branch: String): WorkspaceResult<Unit> {
        refuseWrite()?.let { return it }
        localBranches += branch
        this.branch = branch
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun log(cwd: String, limit: Int, allBranches: Boolean): WorkspaceResult<List<GitCommit>> {
        (readFailure ?: notRepo())?.let { return it }
        val newestFirst = commits.reversed().take(limit)
        return WorkspaceResult.Ok(
            newestFirst.mapIndexed { i, c ->
                GitCommit(
                    hash = c.hash,
                    shortHash = c.hash.take(7),
                    parents = commits.getOrNull(commits.indexOf(c) - 1)?.let { listOf(it.hash) }.orEmpty(),
                    refs = if (i == 0) listOf("HEAD -> refs/heads/${branch ?: "main"}") else emptyList(),
                    author = "Ada",
                    date = "2026-12-20T10:00:00+00:00",
                    subject = c.subject,
                )
            },
        )
    }

    override suspend fun commitDetail(cwd: String, hash: String): WorkspaceResult<GitCommitDetail> {
        val at = commits.indexOfFirst { it.hash == hash }
        if (at < 0) return WorkspaceResult.Failed("GIT_ERROR", "unknown revision")
        val c = commits[at]
        val before = commits.getOrNull(at - 1)?.tree.orEmpty()
        val files = (c.tree.keys + before.keys).toSortedSet().filter { c.tree[it] != before[it] }.map { path ->
            val status = when {
                path !in before -> "A"
                path !in c.tree -> "D"
                else -> "M"
            }
            GitCommitFile(path, null, status, c.tree[path]?.lines()?.size ?: 0, before[path]?.lines()?.size ?: 0)
        }
        return WorkspaceResult.Ok(GitCommitDetail(c.hash, "ada@example.com", c.subject, listOfNotNull(commits.getOrNull(at - 1)?.hash), files, false))
    }

    override suspend fun commitFileDiff(cwd: String, hash: String, path: String, oldPath: String?): WorkspaceResult<CommitFileDiff> {
        val at = commits.indexOfFirst { it.hash == hash }
        val new = commits.getOrNull(at)?.tree?.get(path)?.lines().orEmpty()
        val old = commits.getOrNull(at - 1)?.tree?.get(path)?.lines().orEmpty()
        val body = old.map { "-$it" } + new.map { "+$it" }
        return WorkspaceResult.Ok(CommitFileDiff("@@ -1,${old.size} +1,${new.size} @@\n" + body.joinToString("\n"), tooLarge = false))
    }
}
