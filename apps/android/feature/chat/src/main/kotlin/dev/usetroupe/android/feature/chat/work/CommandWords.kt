package dev.usetroupe.android.feature.chat.work

/** What a shell command is for, where the command itself would be noise: the words while it runs and after it, and its name once it failed. */
private enum class CommandKind(val running: String, val settled: String, val noun: String) {
    Git("Running git", "Ran git", "Git"),
    Tests("Running tests", "Ran tests", "Tests"),
    Lint("Running lint", "Ran lint", "Lint"),
    Build("Building", "Built", "Build"),
    Install("Installing", "Installed", "Install"),
    Other("Running command", "Ran command", "Command"),
}

/**
 * What a program or a task is called when it does this. Gradle writes its tasks in one word (`testDebugUnitTest`); one that
 * builds the tests (`assembleDebugAndroidTest`) does not run them, so building goes first.
 */
private val KIND_NAMES = listOf(
    CommandKind.Build to Regex("""\b(build|compile|assemble|tsc)\b|\b(build|compile|assemble|bundle)[A-Z]\w*"""),
    CommandKind.Tests to Regex("""\b(tests?|jest|vitest|pytest|spec)\b|\btest[A-Z]\w*|\w+Test\b"""),
    CommandKind.Lint to Regex("""\b(lint|biome|eslint|clippy|ktlint|detekt)\b|\blint[A-Z]\w*"""),
    CommandKind.Install to Regex("""\b(install|add)\b"""),
)

/** Programs that do what their first arguments say. The arguments of any other are files and words to look for. */
private val RUNNERS = setOf(
    "bun", "bunx", "npm", "npx", "pnpm", "yarn", "deno", "cargo", "go", "gradle", "gradlew", "mvn", "make", "just", "python", "python3",
    "uv", "poetry", "pip", "pip3", "dotnet", "swift", "xcodebuild", "apt", "apt-get", "brew",
)

/** Programs that start another one. */
private val WRAPPERS = setOf("time", "sudo", "env", "nohup", "exec", "timeout", "nice")

/** The shell's own programs with the name of a task: `test -f <file>` looks for a file. */
private val NOT_A_TASK = setOf("test", "install")

/** They prepare a command and say nothing about it. */
private val PREPARING = setOf("cd", "export", "set", "source", ".", "echo", "date", "sleep", "mkdir", "true")

private val BETWEEN_COMMANDS = Regex("""&&|\|\||;|\n""")
private val BEFORE_A_PROGRAM = Regex("""-.*|\w+=.*|\d+[smh]?""")

/** The kinds of the commands and tasks in a script; what stands behind a pipe only shows the output of the one before it. */
private fun commandKinds(script: String): List<CommandKind> =
    script.take(2_000).substringBefore("<<").split(BETWEEN_COMMANDS).flatMap { command ->
        val words = command.substringBefore('|').trim().trimStart('(').split(Regex("""\s+"""))
            .dropWhile { it in WRAPPERS || BEFORE_A_PROGRAM.matches(it) }
        val program = words.firstOrNull()?.substringAfterLast('/').orEmpty()
        if (program.isEmpty() || program in PREPARING) return@flatMap emptyList()
        if (program == "git") return@flatMap listOf(CommandKind.Git)
        // What follows `-c` or `-e` is source code.
        val tasks = if (program in RUNNERS) words.drop(1).takeWhile { it != "-c" && it != "-e" }.filterNot { it.startsWith("-") || '/' in it || '.' in it }.take(3) else emptyList()
        val names = listOf(program).filterNot { it in NOT_A_TASK } + tasks
        names.mapNotNull { name -> KIND_NAMES.firstOrNull { (_, pattern) -> pattern.containsMatchIn(name) }?.first }.ifEmpty { listOf(CommandKind.Other) }
    }

/** "Running tests", "Building", else "Running command"; "Ran tests" once it no longer runs. */
fun commandWord(command: String, running: Boolean = true): String {
    val kind = commandKinds(command).firstOrNull { it != CommandKind.Other } ?: CommandKind.Other
    return if (running) kind.running else kind.settled
}

private const val SHORT_COMMAND = 40

/**
 * "bun run lint failed"; a script or a long command goes by its kind: "Tests failed". A script that does several things
 * does not say which of them failed, so it is "Command failed".
 */
internal fun failedCommandText(command: String): String {
    val line = command.trim()
    val short = line.length <= SHORT_COMMAND && listOf("\n", "&&", ";", "|").none { it in line }
    val kind = commandKinds(line).distinct().singleOrNull() ?: CommandKind.Other
    return "${if (short) line else kind.noun} failed"
}
