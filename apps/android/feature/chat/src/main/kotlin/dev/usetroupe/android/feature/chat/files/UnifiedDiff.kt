package dev.usetroupe.android.feature.chat.files

import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.DiffLineType
import dev.usetroupe.android.feature.chat.work.diffLines
import dev.usetroupe.android.feature.chat.work.firstChange

/**
 * Git's unified diff text (`/git/diff`, `/git/commit-file-diff`: `trackers/git_tracker/commands.rs:212-259`,
 * `commit_detail.rs:95-104`) as diff rows, one list per hunk. Text with no hunk header is the raw
 * content `/git/diff` answers for an untracked file, so every line is an addition.
 */
object UnifiedDiff {
    private val HUNK = Regex("""^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@""")

    fun parse(text: String): List<List<DiffLine>> {
        if (text.isEmpty()) return emptyList()
        val lines = text.removeSuffix("\n").split('\n')
        if (lines.none { HUNK.containsMatchIn(it) }) {
            return listOf(lines.mapIndexed { index, line -> DiffLine(DiffLineType.Added, line, newLine = index + 1) })
        }
        val hunks = ArrayList<List<DiffLine>>()
        var current: MutableList<DiffLine>? = null
        var oldLine = 0
        var newLine = 0
        for (line in lines) {
            val header = HUNK.find(line)
            if (header != null) {
                current = ArrayList<DiffLine>().also(hunks::add)
                oldLine = header.groupValues[1].toInt()
                newLine = header.groupValues[2].toInt()
                continue
            }
            val hunk = current ?: continue
            when {
                line.startsWith("+") -> hunk += DiffLine(DiffLineType.Added, line.substring(1), newLine = newLine++)
                line.startsWith("-") -> hunk += DiffLine(DiffLineType.Removed, line.substring(1), oldLine = oldLine++)
                line.startsWith(" ") -> hunk += DiffLine(DiffLineType.Context, line.substring(1), oldLine++, newLine++)
                line.startsWith("\\") -> Unit
                line.isEmpty() -> hunk += DiffLine(DiffLineType.Context, "", oldLine++, newLine++)
                else -> current = null
            }
        }
        return hunks
    }

    /** Added and removed line counts of [hunks]. */
    fun counts(hunks: List<List<DiffLine>>): Pair<Int, Int> {
        var added = 0
        var removed = 0
        for (line in hunks.asSequence().flatten()) {
            when (line.type) {
                DiffLineType.Added -> added++
                DiffLineType.Removed -> removed++
                DiffLineType.Context -> Unit
            }
        }
        return added to removed
    }
}

/**
 * What one side changed against [base]: its first few changed rows and the line they start on,
 * for the conflict card (mockup `f-conflict`).
 */
fun changeSummary(base: String, changed: String, maxRows: Int = 4): Pair<List<DiffLine>, Int?> {
    val lines = diffLines(base, changed)
    val start = firstChange(lines)
    val rows = lines.drop(start?.index ?: 0).filter { it.type != DiffLineType.Context }.take(maxRows)
    return rows to start?.line
}
