package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.workspace.GitCommit
import dev.usetroupe.android.core.data.workspace.GitCommitContext
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.GitStatusEntry
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * The host's Git routes over a real repository in [repo], with the commands the host runs
 * (`src-tauri/src/trackers/git_tracker/commands.rs`), so a test can ask Git itself what a commit holds.
 */
class GitWorkspaceApi(val repo: File) : WorkspaceApi by FakeWorkspaceApi() {
    /** Every route that writes, in order: "stage src", "commit". */
    val writes = mutableListOf<String>()

    /** Runs just before the write with this number (from 0), as something else on the computer would. */
    var before: Pair<Int, () -> Unit>? = null

    /** The write that starts with this fails and changes nothing. */
    var failOn: String? = null

    private val errors: File = File.createTempFile("git", ".err").apply { deleteOnExit() }

    init {
        git("init", "-q", "-b", "main")
        git("config", "user.name", "Ada")
        git("config", "user.email", "ada@example.com")
        git("config", "commit.gpgsign", "false")
    }

    class Answer(val code: Int, val out: String, val err: String)

    fun run(vararg args: String, dir: File = repo, input: String = ""): Answer {
        val process = ProcessBuilder(listOf("git") + args).directory(dir).apply {
            environment()["GIT_CONFIG_GLOBAL"] = "/dev/null"
            environment()["GIT_CONFIG_SYSTEM"] = "/dev/null"
            environment()["LC_ALL"] = "C"
        }.redirectError(errors).start()
        process.outputStream.use { it.write(input.toByteArray()) }
        val out = process.inputStream.bufferedReader().readText()
        return Answer(process.waitFor(), out, errors.readText().trim())
    }

    fun git(vararg args: String): String {
        val answer = run(*args)
        check(answer.code == 0) { "git ${args.joinToString(" ")}: ${answer.err}" }
        return answer.out.trimEnd()
    }

    fun write(path: String, text: String) = File(repo, path).run {
        parentFile.mkdirs()
        writeText(text)
    }

    fun remove(path: String) = check(File(repo, path).delete())

    fun commitAll(subject: String) {
        git("add", "-A")
        git("commit", "-q", "-m", subject)
    }

    /** What the last commit changed: "M README.md". */
    fun committed(): List<String> = git("show", "--name-status", "--format=", "--no-renames", "HEAD").lines().filter { it.isNotBlank() }
        .map { line -> "${line.substringBefore('\t')} ${unquoted(line.substringAfter('\t'))}" }

    /** `git status --porcelain`, every file on its own line. */
    fun porcelain(): List<String> = run("status", "--porcelain", "--untracked-files=all").out.lines().filter { it.isNotBlank() }

    private fun <T> write(name: String, block: () -> WorkspaceResult<T>): WorkspaceResult<T> {
        before?.takeIf { it.first == writes.size }?.second?.invoke()
        writes += name
        if (failOn?.let(name::startsWith) == true) return WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, "The computer did not answer.")
        return block()
    }

    private fun Answer.unit(): WorkspaceResult<Unit> = if (code == 0) WorkspaceResult.Ok(Unit) else WorkspaceResult.Failed("GIT_ERROR", err)

    override suspend fun status(cwd: String): WorkspaceResult<List<GitStatusEntry>> = WorkspaceResult.Ok(entries(porcelain()))

    override suspend fun stage(cwd: String, path: String) =
        write("stage $path") { run("--literal-pathspecs", "add", "--", path, dir = File(cwd)).unit() }

    override suspend fun unstage(cwd: String, path: String) = write("unstage $path") {
        val args = if (hasHead()) arrayOf("--literal-pathspecs", "reset", "-q", "HEAD", "--", path) else arrayOf("--literal-pathspecs", "rm", "-q", "--cached", "-r", "--", path)
        run(*args, dir = File(cwd)).unit()
    }

    /** The host has no diff for a folder, and a submodule is one. */
    override suspend fun diff(cwd: String, path: String, staged: Boolean): WorkspaceResult<String> =
        if (File(cwd, path).isDirectory) WorkspaceResult.Ok("") else WorkspaceResult.Ok(run("--literal-pathspecs", "diff", *(if (staged) arrayOf("--cached") else emptyArray()), "--", path, dir = File(cwd)).out)

    override suspend fun commitContext(cwd: String): WorkspaceResult<GitCommitContext> = WorkspaceResult.Ok(
        GitCommitContext(run("symbolic-ref", "--short", "-q", "HEAD").out.trim().ifEmpty { null }, hasUpstream = false, ahead = 0, behind = 0, stagedCount = 0, hasHead = hasHead()),
    )

    private fun hasHead() = run("rev-parse", "--verify", "--quiet", "HEAD").code == 0

    override suspend fun log(cwd: String, limit: Int, allBranches: Boolean): WorkspaceResult<List<GitCommit>> = WorkspaceResult.Ok(
        run("log", "-n", "$limit", "--format=%H", dir = File(cwd)).out.lines().filter { it.isNotBlank() }
            .map { GitCommit(it, it.take(7), emptyList(), emptyList(), "Ada", "2026-12-20T10:00:00+00:00", "") },
    )

    override suspend fun commit(cwd: String, summary: String, description: String, expectedHead: String?) = write("commit") {
        val head = run("rev-parse", "--verify", "--quiet", "HEAD").out.trim()
        when {
            expectedHead != null && expectedHead != head -> WorkspaceResult.Failed(WorkspaceCodes.PRECONDITION_FAILED, "HEAD moved")
            run("diff", "--cached", "--name-only").out.isBlank() -> WorkspaceResult.Failed("GIT_ERROR", "Nothing staged to commit")
            else -> run("commit", "-q", "-F", "-", dir = File(cwd), input = if (description.isEmpty()) summary else "$summary\n\n$description").unit()
        }
    }

    companion object {
        /** `git status --porcelain` lines as `/git/status` answers them (`git_get_status_detail_from_output`). */
        fun entries(porcelain: List<String>): List<GitStatusEntry> = porcelain.flatMap { line ->
            val (index, folder) = line[0] to line[1]
            val path = unquoted(line.drop(3).substringAfter(" -> "))
            listOfNotNull(
                GitStatusEntry(path, status(index), staged = true).takeIf { index != ' ' && index != '?' },
                GitStatusEntry(path, status(folder), staged = false).takeIf { folder != ' ' },
            )
        }

        /** Git writes `"two words.txt"` and `"caf\303\251.txt"`; the host takes this off (`unquote_git_path`). */
        private fun unquoted(name: String): String {
            if (!name.startsWith('"')) return name
            val bytes = ByteArrayOutputStream()
            var i = 1
            while (i < name.length - 1) {
                val octal = OCTAL.matchAt(name, i)
                when {
                    octal != null -> bytes.write(octal.value.drop(1).toInt(8))
                    name[i] == '\\' -> bytes.write(name[++i].code)
                    else -> bytes.write(name[i].toString().toByteArray())
                }
                i += octal?.value?.length ?: 1
            }
            return bytes.toString(Charsets.UTF_8.name())
        }

        private val OCTAL = Regex("""\\[0-7]{3}""")

        private fun status(letter: Char) = when (letter) {
            'A' -> GitFileStatus.Added
            'D' -> GitFileStatus.Deleted
            'R' -> GitFileStatus.Renamed
            '?' -> GitFileStatus.Untracked
            else -> GitFileStatus.Modified
        }
    }
}
