package dev.usetroupe.android.feature.chat.work

/** What a shell command is for, where the command itself would be noise: the words while it runs, and its name once it failed. */
private enum class CommandKind(val running: String, val noun: String, val pattern: Regex) {
    Git("Running git", "Git", Regex("""^git\b""")),
    Tests("Running tests", "Tests", Regex("""\b(test|tests|jest|vitest|pytest|spec)\b""")),
    Lint("Running lint", "Lint", Regex("""\b(lint|biome|eslint|clippy|ktlint|detekt)\b""")),
    Build("Building", "Build", Regex("""\b(build|compile|assemble\w*|tsc)\b""")),
    Install("Installing", "Install", Regex("""\b(install|add)\b""")),
    Other("Running command", "Command", Regex("")),
}

/** Going to a folder first says nothing about the command, and the folder's name can look like one. */
private val GO_TO_FOLDER = Regex("""^cd\s+("[^"]*"|'[^']*'|\S+?)\s*(&&|;)\s*""")

private fun commandKind(command: String): CommandKind {
    val head = command.trim().lowercase().replaceFirst(GO_TO_FOLDER, "").take(120)
    return CommandKind.entries.first { it.pattern.containsMatchIn(head) }
}

/** "Running tests", "Building", else "Running command". */
fun commandWord(command: String): String = commandKind(command).running

private const val SHORT_COMMAND = 40

/** "bun run lint failed"; a script or a long command goes by its kind: "Tests failed", "Command failed". */
internal fun failedCommandText(command: String): String {
    val line = command.trim()
    val short = line.length <= SHORT_COMMAND && listOf("\n", "&&", ";", "|").none { it in line }
    return "${if (short) line else commandKind(line).noun} failed"
}
