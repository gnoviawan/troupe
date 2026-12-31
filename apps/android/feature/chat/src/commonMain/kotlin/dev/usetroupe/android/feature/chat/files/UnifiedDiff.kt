package dev.usetroupe.android.feature.chat.files

import dev.usetroupe.android.feature.chat.work.DiffHunk
import dev.usetroupe.android.feature.chat.work.DiffLine
import dev.usetroupe.android.feature.chat.work.DiffLineType
import dev.usetroupe.android.feature.chat.work.diffLines
import dev.usetroupe.android.feature.chat.work.firstChange

/**
 * Git's unified diff text (`/git/diff`, `/git/commit-file-diff`: `trackers/git_tracker/commands.rs:212-259`,
 * `commit_detail.rs:95-104`) as hunks with their headers. Text with no hunk header is the raw
 * content `/git/diff` answers for an untracked file, so every line is an addition in one hunk.
 */
object UnifiedDiff {
    private val HUNK = Regex("""^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@ ?(.*)$""")

    fun parse(text: String): List<DiffHunk> {
        if (text.isEmpty()) return emptyList()
        val lines = text.removeSuffix("\n").split('\n')
        if (lines.none { HUNK.containsMatchIn(it) }) {
            val added = lines.mapIndexed { index, line -> DiffLine(DiffLineType.Added, line, newLine = index + 1) }
            return listOf(DiffHunk(oldStart = 0, oldCount = 0, newStart = 1, newCount = added.size, lines = added))
        }
        val hunks = ArrayList<DiffHunk>()
        var header: MatchResult? = null
        var rows = ArrayList<DiffLine>()
        var oldLine = 0
        var newLine = 0
        fun close() {
            val h = header ?: return
            val v = h.groupValues
            hunks += DiffHunk(
                oldStart = v[1].toInt(),
                oldCount = v[2].ifEmpty { "1" }.toInt(),
                newStart = v[3].toInt(),
                newCount = v[4].ifEmpty { "1" }.toInt(),
                lines = rows,
                section = v[5].trim().ifEmpty { null },
            )
            header = null
        }
        for (line in lines) {
            val match = HUNK.find(line)
            if (match != null) {
                close()
                header = match
                rows = ArrayList()
                oldLine = match.groupValues[1].toInt()
                newLine = match.groupValues[3].toInt()
                continue
            }
            if (header == null) continue
            when {
                line.startsWith("+") -> rows += DiffLine(DiffLineType.Added, line.substring(1), newLine = newLine++)
                line.startsWith("-") -> rows += DiffLine(DiffLineType.Removed, line.substring(1), oldLine = oldLine++)
                line.startsWith(" ") -> rows += DiffLine(DiffLineType.Context, line.substring(1), oldLine++, newLine++)
                line.startsWith("\\") -> Unit
                line.isEmpty() -> rows += DiffLine(DiffLineType.Context, "", oldLine++, newLine++)
                else -> close()
            }
        }
        close()
        return hunks
    }

    /** Added and removed line counts of [hunks]. */
    fun counts(hunks: List<DiffHunk>): Pair<Int, Int> {
        var added = 0
        var removed = 0
        for (line in hunks.asSequence().flatMap { it.lines }) {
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
