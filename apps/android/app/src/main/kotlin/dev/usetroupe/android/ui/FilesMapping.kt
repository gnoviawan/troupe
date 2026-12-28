package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.FsEntry
import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isTooOld
import dev.usetroupe.android.feature.chat.files.FileBody
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.projects.files.ChangeRowUi
import dev.usetroupe.android.feature.projects.files.Crumb
import dev.usetroupe.android.feature.projects.files.FileRowUi
import dev.usetroupe.android.feature.projects.files.GitAction
import dev.usetroupe.android.feature.projects.files.GitHelp
import dev.usetroupe.android.feature.projects.files.GitMark
import dev.usetroupe.android.feature.projects.files.GitTrouble
import dev.usetroupe.android.feature.projects.files.GitWord
import dev.usetroupe.android.feature.projects.files.Tick
import java.time.Duration
import java.time.Instant
import java.time.OffsetDateTime
import java.util.Locale

/**
 * The project checkout the Files tab shows: the active project's folder on the active host.
 * Git runs in [root] too; the host finds the repository from there.
 */
data class Checkout(val hostId: String, val projectId: String, val name: String, val root: String)

/** The Git picture of a checkout: `/git/status`, `/git/diff-stat` and `/git/commit-context`. */
data class GitSnapshot(
    val entries: List<GitStatusEntry> = emptyList(),
    val stat: GitDiffStat? = null,
    val context: GitCommitContext? = null,
) {
    val changes: List<FileChange> by lazy { CommitTicks.changes(entries) }
}

/** Pure mapping from the routes' answers to the Files screens' rows and words. */
object FilesMapping {
    const val READ_ONLY = "This computer lets this phone read files but not change them."
    const val NO_NAME = "the computer"
    const val NOT_A_REPO = "This folder is not a git repository."

    /** [path] relative to [root], "" for the root itself. */
    fun relative(root: String, path: String): String =
        if (path == root) "" else path.removePrefix(root.trimEnd('/') + "/")

    fun parent(path: String): String = path.substringBeforeLast('/', "")

    fun name(path: String): String = path.substringAfterLast('/')

    fun join(dir: String, name: String): String = if (dir.isEmpty()) name else "${dir.trimEnd('/')}/$name"

    /** "{stem} copy{ext}" in the same folder, as the PWA names a duplicate, then "copy 2" and on. */
    fun copyName(name: String, taken: Set<String>): String {
        val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
        val stem = name.substring(0, dot)
        val ext = name.substring(dot)
        var n = 1
        while (true) {
            val candidate = if (n == 1) "$stem copy$ext" else "$stem copy $n$ext"
            if (candidate !in taken) return candidate
            n++
        }
    }

    fun crumbs(checkout: Checkout, folder: String): List<Crumb> {
        val out = mutableListOf(Crumb(checkout.name, checkout.root))
        var path = checkout.root
        for (part in relative(checkout.root, folder).split('/').filter { it.isNotEmpty() }) {
            path = join(path, part)
            out += Crumb(part, path)
        }
        return out
    }

    /** The repository root on the host: diff-stat names it; the project folder otherwise. */
    fun repoRoot(checkout: Checkout, git: GitSnapshot): String = git.stat?.root?.ifEmpty { null } ?: checkout.root

    /** An absolute host path as `/git/status` names it (relative to the repository root), or null outside it. */
    fun gitPath(repoRoot: String, path: String): String? {
        val prefix = repoRoot.trimEnd('/') + "/"
        return if (path.startsWith(prefix)) path.removePrefix(prefix) else null
    }

    fun word(status: GitFileStatus): GitWord = when (status) {
        GitFileStatus.Added -> GitWord.Added
        GitFileStatus.Modified -> GitWord.Modified
        GitFileStatus.Deleted -> GitWord.Deleted
        GitFileStatus.Renamed -> GitWord.Renamed
        GitFileStatus.Untracked -> GitWord.Untracked
    }

    fun changedStatus(status: GitFileStatus): ChangedFileStatus = when (status) {
        GitFileStatus.Added -> ChangedFileStatus.Added
        GitFileStatus.Modified -> ChangedFileStatus.Modified
        GitFileStatus.Deleted -> ChangedFileStatus.Deleted
        GitFileStatus.Renamed -> ChangedFileStatus.Renamed
        GitFileStatus.Untracked -> ChangedFileStatus.Untracked
    }

    /** One file's mark: its working-tree change first, else its staged one, with diff-stat's counts. */
    fun mark(git: GitSnapshot, gitPath: String): GitMark? {
        val entries = git.entries.filter { it.path == gitPath }
        val entry = entries.firstOrNull { !it.staged } ?: entries.firstOrNull() ?: return null
        val counts = git.stat?.files?.get(gitPath)
        return GitMark(word(entry.status), counts?.added ?: 0, counts?.removed ?: 0)
    }

    /** Where the project's folder lies in its repository: "" at the top, else "apps/web/". */
    fun prefix(checkout: Checkout, git: GitSnapshot): String = gitPath(repoRoot(checkout, git), checkout.root)?.let { "$it/" }.orEmpty()

    fun ticks(checkout: Checkout, git: GitSnapshot, chosen: Map<String, ChosenTick>): Map<String, Tick> {
        val prefix = prefix(checkout, git)
        return CommitTicks.ticks(git.changes, chosen) { it.path.startsWith(prefix) }
    }

    fun rows(checkout: Checkout, entries: List<FsEntry>, git: GitSnapshot, nowMs: Long): List<FileRowUi> {
        val repo = repoRoot(checkout, git)
        return entries.map { entry ->
            val rel = relative(checkout.root, entry.path)
            FileRowUi(
                path = entry.path,
                name = entry.name,
                dir = parent(rel),
                isDirectory = entry.isDirectory,
                meta = if (entry.isDirectory) "" else "${size(entry.size)} · ${ago(entry.modifiedAt, nowMs)}",
                git = if (entry.isDirectory) null else gitPath(repo, entry.path)?.let { mark(git, it) },
                ignored = entry.ignored,
            )
        }
    }

    fun changeRows(checkout: Checkout, git: GitSnapshot, chosen: Map<String, ChosenTick>): List<ChangeRowUi> {
        val prefix = prefix(checkout, git)
        val ticks = ticks(checkout, git, chosen)
        return git.changes.map { change ->
            val inFolder = change.path.startsWith(prefix)
            val choices = CommitTicks.choices(change, inFolder)
            val tick = ticks.getValue(change.path)
            val counts = git.stat?.files?.get(change.path)
            val path = change.path.trimEnd('/')
            ChangeRowUi(
                path = change.path,
                name = name(path),
                dir = parent(path),
                word = word(change),
                added = counts?.added ?: 0,
                removed = counts?.removed ?: 0,
                tick = tick,
                canTick = choices.size > 1,
                canLeaveOut = Tick.Out in choices && Tick.In in choices,
                note = when {
                    change.isRepository -> "its own repository"
                    tick == Tick.Part -> "staged in part"
                    change.staged != null && change.unstaged != null -> "the whole file"
                    change.staged == GitFileStatus.Renamed -> "old and new name go in together"
                    !inFolder -> "outside this project"
                    else -> null
                },
            )
        }
    }

    /** What happened to the file as a whole: a new file someone also edited is still new. */
    private fun word(change: FileChange): GitWord = when {
        change.staged == null -> word(change.unstaged ?: GitFileStatus.Modified)
        change.staged == GitFileStatus.Modified && change.unstaged == GitFileStatus.Deleted -> GitWord.Deleted
        else -> word(change.staged)
    }

    /** Which side of a changed file its diff shows: what the commit takes, else what the folder has. */
    fun diffsStaged(row: ChangeRowUi, git: GitSnapshot): Boolean =
        row.tick == Tick.Part || git.entries.none { it.path == row.path && !it.staged }

    /** What the header says after the computer: "main", "main, 1 ahead". */
    fun branchLine(context: GitCommitContext?): String? {
        val ctx = context ?: return null
        val branch = ctx.branch ?: return "detached HEAD"
        return listOfNotNull(branch, "${ctx.ahead} ahead".takeIf { ctx.ahead > 0 }, "${ctx.behind} behind".takeIf { ctx.behind > 0 }).joinToString(", ")
    }

    /** The first line that says something is the commit's title, the rest its description. */
    fun splitMessage(message: String): Pair<String, String> {
        val text = message.trim()
        return text.substringBefore('\n').trim() to text.substringAfter('\n', "").trim()
    }

    fun upstream(context: GitCommitContext?): String? = when {
        context == null -> null
        context.branch == null -> "Detached HEAD"
        !context.hasUpstream -> "Not published yet"
        context.ahead > 0 && context.behind > 0 -> "${context.ahead} ahead, ${context.behind} behind origin"
        context.ahead > 0 -> "${context.ahead} ahead of origin"
        context.behind > 0 -> "${context.behind} behind origin"
        else -> "Up to date with origin"
    }

    /**
     * The one button. It commits; with nothing written and something to push it pushes. A branch the
     * remote does not have yet has no count, only "Publish"; next to changed files that is offered once
     * the repository is known to have a remote ([hasRemote]).
     */
    fun action(context: GitCommitContext?, rows: List<ChangeRowUi>, message: String, hasRemote: Boolean): GitAction? {
        val push = context?.takeIf { it.branch != null && it.hasHead }?.let { ctx ->
            when {
                ctx.hasUpstream && ctx.ahead > 0 ->
                    GitAction.Push("Push ${ctx.ahead}", if (ctx.ahead == 1) "Push 1 commit" else "Push ${ctx.ahead} commits", enabled = true)
                !ctx.hasUpstream && (rows.isEmpty() || hasRemote) -> GitAction.Push("Publish", "Publish ${ctx.branch}", enabled = true)
                else -> null
            }
        }
        if (rows.isEmpty()) return push
        if (message.isBlank() && push != null) return push
        return GitAction.Commit(enabled = message.isNotBlank() && rows.any { it.tick != Tick.Out })
    }

    /** Why a commit did not happen, null when it did. Every one of these leaves the files as they were. */
    fun commitTrouble(result: CommitResult, computer: String): GitTrouble? = when (result) {
        CommitResult.Done -> null
        CommitResult.Moved -> GitTrouble("Files changed on $computer in the meantime. Check the ticks, then commit again.")
        is CommitResult.OtherBranch -> otherBranch(result.now, computer, "committed")
        CommitResult.NoRoot -> GitTrouble("${first(computer)} did not say where this repository starts, so nothing was committed.")
        is CommitResult.Conflict -> GitTrouble("${name(result.path)} has a merge conflict. Solve it on $computer first.", GitHelp.Terminal)
        is CommitResult.NotAdded -> GitTrouble(
            if (result.partStaged) "${name(result.path)} could not be added whole. Switch it to \"staged in part\", then commit again."
            else "${name(result.path)} could not be added. Leave it out, then commit again.",
        )
        is CommitResult.Failed -> {
            val text = result.failure.message
            when {
                result.failure.code == WorkspaceCodes.UNREACHABLE && result.path == null ->
                    GitTrouble("${first(computer)} did not answer. Look at Git history before you commit again.")
                result.failure.code == WorkspaceCodes.UNREACHABLE -> GitTrouble("${first(computer)} did not answer. Nothing was committed.")
                "unmerged files" in text || "unresolved conflict" in text ->
                    GitTrouble("Some files have merge conflicts. Solve them on $computer first.", GitHelp.Terminal)
                "tell me who you are" in text || "unable to auto-detect email" in text ->
                    GitTrouble("Git on $computer does not know who you are. Set your name and email there, then commit again.", GitHelp.Terminal)
                result.path != null -> GitTrouble("Couldn't add ${name(result.path)}. Nothing was committed.\n${firstLines(text)}")
                else -> GitTrouble("Couldn't commit.\n${firstLines(text)}")
            }
        }
    }

    /** The header shows [now] by then. */
    fun otherBranch(now: String?, computer: String, done: String): GitTrouble =
        GitTrouble("${first(computer)} is on ${now ?: "no branch"} now, so nothing was $done.")

    /** Why a push did not arrive, with the next step. The computer has no pull route, so "pull" happens in its terminal. */
    fun pushTrouble(failure: WorkspaceResult.Failed, branch: String, computer: String): GitTrouble {
        val m = failure.message.lowercase(Locale.ROOT)
        return when {
            failure.code == WorkspaceCodes.UNREACHABLE -> GitTrouble("${first(computer)} did not answer. Push again when it does.")
            "could not read username" in m || "authentication failed" in m || "permission denied" in m || "403" in m ->
                GitTrouble("${first(computer)} is not signed in to the remote. Sign in there, then push again.", GitHelp.Terminal)
            "non-fast-forward" in m || "fetch first" in m ->
                GitTrouble("Origin has commits that $branch does not have. Pull them on $computer, then push again.", GitHelp.Terminal)
            "no configured push destination" in m || "does not appear to be a git repository" in m || "no such remote" in m ->
                GitTrouble("This repository has no remote to push to. Add one on $computer.", GitHelp.Terminal)
            else -> GitTrouble("Couldn't push.\n${firstLines(failure.message)}", GitHelp.Terminal)
        }
    }

    /** Why the folder or Git could not be read. */
    fun unread(failure: WorkspaceResult.Failed, computer: String): String = when {
        failure.isTooOld() -> "${first(computer)} runs an older Troupe. Update it to see its files here."
        failure.code == WorkspaceCodes.UNREACHABLE -> "${first(computer)} did not answer."
        failure.message.contains("not a git repository", ignoreCase = true) -> NOT_A_REPO
        else -> failure.message
    }

    /** Beside what was read before, when a new read got no answer although the computer is connected. */
    fun stale(computer: String): String = "${first(computer)} did not answer. This list may be old."

    /** A computer without a known name is "the computer", which starts a sentence with a capital. */
    private fun first(computer: String): String = if (computer == NO_NAME) "The computer" else computer

    private fun firstLines(message: String): String = message.lineSequence().filter { it.isNotBlank() }.take(6).joinToString("\n") { it.trimEnd() }

    /**
     * Local branches and how many remote ones `git branch -a --format=%(refname:short)` listed
     * (`git_api.rs:874-920`): remote refs read `origin/main`, and `origin` alone is `origin/HEAD`.
     */
    fun splitBranches(names: List<String>): Pair<List<String>, Int> {
        val remotes = buildSet {
            add("origin")
            for (name in names) if ('/' !in name && names.any { it.startsWith("$name/") }) add(name)
        }
        val remote = names.filter { name -> remotes.any { name.startsWith("$it/") } }
        val local = names.filter { it !in remotes && it !in remote }
        return local to remote.count { !it.endsWith("/HEAD") }
    }

    /** The viewer's body for a `/fs/read` answer: the PWA's `UnsupportedFileView` headlines. */
    fun body(path: String, result: WorkspaceResult<String>): FileBody = when (result) {
        is WorkspaceResult.Ok -> FileBody.Text(result.value, language(path), markdown = isMarkdown(path))
        is WorkspaceResult.Failed -> when (result.code) {
            WorkspaceCodes.FILE_TOO_LARGE -> FileBody.Unsupported("This file is too large to preview", "Files over 1 MB stay on the computer.")
            WorkspaceCodes.BINARY_FILE -> FileBody.Unsupported("This file can't be previewed", "It is not a text file.")
            else -> FileBody.Unsupported("This file couldn't be read", result.message)
        }
    }

    fun isMarkdown(path: String): Boolean = extension(path) in setOf("md", "markdown", "mdx")

    private fun extension(path: String): String = name(path).substringAfterLast('.', "").lowercase(Locale.ROOT)

    /** A lexer name for the chat highlighter (`transcript/highlight/Languages.kt`); unknown names stay plain. */
    fun language(path: String): String? = when (val ext = extension(path)) {
        "" -> null
        "ts", "mts", "cts" -> "typescript"
        "js", "mjs", "cjs" -> "javascript"
        "kt", "kts" -> "kotlin"
        "rs" -> "rust"
        "py" -> "python"
        "yml" -> "yaml"
        "md", "markdown", "mdx" -> "markdown"
        "sh", "bash", "zsh" -> "bash"
        "htm" -> "html"
        else -> ext
    }

    fun size(bytes: Long): String = when {
        bytes < 1024 -> "$bytes B"
        bytes < 1024 * 1024 -> String.format(Locale.ROOT, "%.1f KB", bytes / 1024.0).replace(".0 ", " ")
        else -> String.format(Locale.ROOT, "%.1f MB", bytes / (1024.0 * 1024.0)).replace(".0 ", " ")
    }

    fun ago(epochMs: Long, nowMs: Long): String {
        val minutes = (nowMs - epochMs).coerceAtLeast(0) / 60_000
        return when {
            minutes < 1 -> "just now"
            minutes < 60 -> "${minutes}m ago"
            minutes < 24 * 60 -> "${minutes / 60}h ago"
            minutes < 2 * 24 * 60 -> "yesterday"
            minutes < 7 * 24 * 60 -> "${minutes / (24 * 60)} days ago"
            minutes < 14 * 24 * 60 -> "last week"
            else -> "${minutes / (7 * 24 * 60)} weeks ago"
        }
    }

    /** History's short time ("1h", "3d") for git's strict ISO 8601 date (`commands.rs:733-786`). */
    fun shortAgo(isoDate: String, nowMs: Long): String {
        val then = runCatching { OffsetDateTime.parse(isoDate).toInstant() }.getOrNull() ?: return ""
        val d = Duration.between(then, Instant.ofEpochMilli(nowMs)).coerceAtLeast(Duration.ZERO)
        return when {
            d.toMinutes() < 1 -> "now"
            d.toHours() < 1 -> "${d.toMinutes()}m"
            d.toDays() < 1 -> "${d.toHours()}h"
            d.toDays() < 30 -> "${d.toDays()}d"
            d.toDays() < 365 -> "${d.toDays() / 30}mo"
            else -> "${d.toDays() / 365}y"
        }
    }

    /**
     * `%D` with `--decorate=full` (`commands.rs:733-786`) as short labels, and whether HEAD is
     * here: `HEAD -> refs/heads/main` reads `main`, `refs/remotes/origin/main` reads `origin/main`.
     */
    fun refs(raw: List<String>): Pair<List<String>, Boolean> {
        var head = false
        val labels = raw.mapNotNull { ref ->
            var r = ref.trim()
            if (r.startsWith("HEAD -> ")) {
                head = true
                r = r.removePrefix("HEAD -> ")
            }
            when {
                r == "HEAD" -> {
                    head = true
                    null
                }
                r.endsWith("/HEAD") -> null
                r.startsWith("tag: ") -> r.removePrefix("tag: ").removePrefix("refs/tags/")
                r.startsWith("refs/heads/") -> r.removePrefix("refs/heads/")
                r.startsWith("refs/remotes/") -> r.removePrefix("refs/remotes/")
                else -> r
            }
        }
        return labels to head
    }

    /**
     * A commit message's body without the host's ledger trailer: a ledgered `/git/commit` stamps
     * `Termul-Command-Id: <id>` (`src-tauri/src/trackers/git_tracker/commit_stamp.rs`), which is
     * bookkeeping, not prose.
     */
    fun commitBody(message: String): String =
        message.substringAfter('\n', "").lines().filterNot { it.startsWith("Termul-Command-Id:") }.joinToString("\n").trim()

    fun commitStatus(letter: String): ChangedFileStatus = when (letter) {
        "A", "C" -> ChangedFileStatus.Added
        "D" -> ChangedFileStatus.Deleted
        "R" -> ChangedFileStatus.Renamed
        else -> ChangedFileStatus.Modified
    }
}
