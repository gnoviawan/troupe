package dev.usetroupe.android.feature.chat.work

import dev.usetroupe.android.feature.chat.ContentMemo

/*
 * Line diff for edit cards, ported from `components/chat/tool-call-format.ts:205-528`: trim shared
 * edges, LCS when the middle fits the work bound, else a patience-style anchor chain, else a
 * truthful dump. Unchanged stretches more than 3 lines from a change fold into `···`.
 */

enum class DiffLineType { Added, Removed, Context }

/** One diff row; [oldLine] / [newLine] are 1-based and absent for pure additions / removals. */
data class DiffLine(val type: DiffLineType, val text: String, val oldLine: Int? = null, val newLine: Int? = null)

/** The fold marker row's text. */
const val DIFF_FOLD = "···"

private const val MAX_LCS_CELLS = 2_000_000
private const val MAX_ANCHOR_DEPTH = 24
private const val CONTEXT_LINES = 3

private enum class OpType { Keep, Remove, Insert }

private class EditOp(val type: OpType, val text: String, val oldIdx: Int, val newIdx: Int)

/** Split into lines: no spurious trailing empty line, trailing CR trimmed (`splitLines`). */
private fun splitLines(text: String): List<String> {
    if (text.isEmpty()) return emptyList()
    val parts = text.split('\n').toMutableList()
    if (parts.isNotEmpty() && parts.last().isEmpty()) parts.removeAt(parts.size - 1)
    return parts.map { it.removeSuffix("\r") }
}

private fun commonPrefix(a: List<String>, b: List<String>, a0: Int, a1: Int, b0: Int, b1: Int): Int {
    var k = 0
    while (a0 + k < a1 && b0 + k < b1 && a[a0 + k] == b[b0 + k]) k++
    return k
}

private fun commonSuffix(a: List<String>, b: List<String>, a0: Int, a1: Int, b0: Int, b1: Int): Int {
    var k = 0
    while (a1 - 1 - k >= a0 && b1 - 1 - k >= b0 && a[a1 - 1 - k] == b[b1 - 1 - k]) k++
    return k
}

private fun lcsEmit(a: List<String>, b: List<String>, a0: Int, a1: Int, b0: Int, b1: Int, ops: MutableList<EditOp>) {
    val m = a1 - a0
    val n = b1 - b0
    val stride = n + 1
    val table = IntArray((m + 1) * stride)
    for (i in 1..m) {
        val row = i * stride
        val prev = row - stride
        for (j in 1..n) {
            table[row + j] = if (a[a0 + i - 1] == b[b0 + j - 1]) {
                table[prev + j - 1] + 1
            } else {
                maxOf(table[row + j - 1], table[prev + j])
            }
        }
    }
    val tail = ArrayList<EditOp>()
    var i = m
    var j = n
    while (i > 0 || j > 0) {
        if (i > 0 && j > 0 && a[a0 + i - 1] == b[b0 + j - 1]) {
            tail += EditOp(OpType.Keep, a[a0 + i - 1], a0 + i, b0 + j)
            i--
            j--
        } else if (j > 0 && (i == 0 || table[i * stride + j - 1] >= table[(i - 1) * stride + j])) {
            tail += EditOp(OpType.Insert, b[b0 + j - 1], a0 + i, b0 + j)
            j--
        } else {
            tail += EditOp(OpType.Remove, a[a0 + i - 1], a0 + i, b0 + j)
            i--
        }
    }
    for (k in tail.indices.reversed()) ops += tail[k]
}

/** Every old line removed, every new line added. */
private fun dumpRange(a: List<String>, b: List<String>, a0: Int, a1: Int, b0: Int, b1: Int, ops: MutableList<EditOp>) {
    for (i in a0 until a1) ops += EditOp(OpType.Remove, a[i], i + 1, b0)
    for (j in b0 until b1) ops += EditOp(OpType.Insert, b[j], a1, j + 1)
}

private fun anchorEmit(
    a: List<String>,
    b: List<String>,
    a0: Int,
    a1: Int,
    b0: Int,
    b1: Int,
    ops: MutableList<EditOp>,
    depth: Int,
) {
    val countA = HashMap<String, Int>()
    for (i in a0 until a1) countA[a[i]] = (countA[a[i]] ?: 0) + 1
    val countB = HashMap<String, Int>()
    for (j in b0 until b1) countB[b[j]] = (countB[b[j]] ?: 0) + 1
    val bUnique = HashMap<String, Int>()
    for (j in b0 until b1) {
        val line = b[j]
        if (countB[line] == 1 && countA[line] == 1) bUnique[line] = j
    }
    val anchors = ArrayList<Pair<Int, Int>>()
    var lastB = -1
    for (i in a0 until a1) {
        if (countA[a[i]] != 1) continue
        val bi = bUnique[a[i]]
        if (bi != null && bi > lastB) {
            anchors += i to bi
            lastB = bi
        }
    }
    if (anchors.isEmpty()) {
        dumpRange(a, b, a0, a1, b0, b1, ops)
        return
    }
    var pa = a0
    var pb = b0
    for ((ai, bi) in anchors) {
        diffRange(a, b, pa, ai, pb, bi, ops, depth + 1)
        ops += EditOp(OpType.Keep, a[ai], ai + 1, bi + 1)
        pa = ai + 1
        pb = bi + 1
    }
    diffRange(a, b, pa, a1, pb, b1, ops, depth + 1)
}

private fun diffRange(
    a: List<String>,
    b: List<String>,
    start0: Int,
    a1: Int,
    startB: Int,
    b1: Int,
    ops: MutableList<EditOp>,
    depth: Int,
) {
    val head = commonPrefix(a, b, start0, a1, startB, b1)
    for (k in 0 until head) ops += EditOp(OpType.Keep, a[start0 + k], start0 + k + 1, startB + k + 1)
    val a0 = start0 + head
    val b0 = startB + head
    val tail = commonSuffix(a, b, a0, a1, b0, b1)
    val aEnd = a1 - tail
    val bEnd = b1 - tail
    when {
        aEnd - a0 == 0 || bEnd - b0 == 0 -> dumpRange(a, b, a0, aEnd, b0, bEnd, ops)
        (aEnd - a0).toLong() * (bEnd - b0) <= MAX_LCS_CELLS -> lcsEmit(a, b, a0, aEnd, b0, bEnd, ops)
        depth < MAX_ANCHOR_DEPTH -> anchorEmit(a, b, a0, aEnd, b0, bEnd, ops, depth)
        else -> dumpRange(a, b, a0, aEnd, b0, bEnd, ops)
    }
    for (k in 0 until tail) ops += EditOp(OpType.Keep, a[aEnd + k], aEnd + k + 1, bEnd + k + 1)
}

private fun diffOps(oldLines: List<String>, newLines: List<String>): List<EditOp> {
    val ops = ArrayList<EditOp>()
    diffRange(oldLines, newLines, 0, oldLines.size, 0, newLines.size, ops, 0)
    return ops
}

private fun foldContext(ops: List<EditOp>, contextLines: Int): List<DiffLine> {
    val keep = BooleanArray(ops.size)
    for (k in ops.indices) {
        if (ops[k].type != OpType.Keep) {
            val lo = maxOf(0, k - contextLines)
            val hi = minOf(ops.size - 1, k + contextLines)
            for (c in lo..hi) keep[c] = true
        }
    }
    val result = ArrayList<DiffLine>()
    var lastKeptIdx = -1
    for (k in ops.indices) {
        if (!keep[k]) continue
        val op = ops[k]
        if (lastKeptIdx >= 0 && k > lastKeptIdx + 1) result += DiffLine(DiffLineType.Context, DIFF_FOLD)
        result += when (op.type) {
            OpType.Keep -> DiffLine(DiffLineType.Context, op.text, oldLine = op.oldIdx, newLine = op.newIdx)
            OpType.Remove -> DiffLine(DiffLineType.Removed, op.text, oldLine = op.oldIdx)
            OpType.Insert -> DiffLine(DiffLineType.Added, op.text, newLine = op.newIdx)
        }
        lastKeptIdx = k
    }
    return result
}

/**
 * The changed lines of an edit with 3 lines of context, from full file contents. No old text is a
 * new file (all added); empty new text is a deletion (all removed) (`diffLines`, `:486-502`).
 */
fun diffLines(oldText: String?, newText: String): List<DiffLine> =
    DiffMemo.lines.getOrPut(DiffKey(oldText, newText)) { computeDiffLines(oldText, newText) }

/** The texts of one edit. Equal texts are usually the same instances, so a hit costs no string compare. */
private data class DiffKey(val oldText: String?, val newText: String)

/**
 * Diffs by content. An edit card's stat is read by every work update (changed files, the card's
 * summary) and its rows by every composition of the card; both are full-file diffs.
 */
internal object DiffMemo {
    val lines = ContentMemo<Any, List<DiffLine>>(64)
    val counts = ContentMemo<Any, LineStat>(512)
    val hunks = ContentMemo<Any, List<DiffHunk>>(16)
}

private fun computeDiffLines(oldText: String?, newText: String): List<DiffLine> {
    val oldLines = splitLines(oldText ?: "")
    val newLines = splitLines(newText)
    if (oldText.isNullOrEmpty()) {
        return newLines.mapIndexed { idx, text -> DiffLine(DiffLineType.Added, text, newLine = idx + 1) }
    }
    if (newText.isEmpty()) {
        return oldLines.mapIndexed { idx, text -> DiffLine(DiffLineType.Removed, text, oldLine = idx + 1) }
    }
    return foldContext(diffOps(oldLines, newLines), CONTEXT_LINES)
}

/** Real added / removed line counts from the same bounded diff (`diffLineCounts`, `:509-534`). */
fun diffLineCounts(oldText: String?, newText: String): LineStat =
    DiffMemo.counts.getOrPut(DiffKey(oldText, newText)) { computeDiffLineCounts(oldText, newText) }

private fun computeDiffLineCounts(oldText: String?, newText: String): LineStat {
    val oldLines = splitLines(oldText ?: "")
    val newLines = splitLines(newText)
    if (oldText.isNullOrEmpty()) return LineStat(newLines.size, 0)
    if (newText.isEmpty()) return LineStat(0, oldLines.size)
    var added = 0
    var removed = 0
    for (op in diffOps(oldLines, newLines)) {
        when (op.type) {
            OpType.Insert -> added++
            OpType.Remove -> removed++
            OpType.Keep -> Unit
        }
    }
    return LineStat(added, removed)
}

/** The first changed row's index and its 1-based line in the new file (`firstChange`, `:541-550`). */
data class DiffChange(val index: Int, val line: Int)

fun firstChange(lines: List<DiffLine>): DiffChange? {
    var lastNewLine = 0
    for ((index, row) in lines.withIndex()) {
        if (row.type == DiffLineType.Added) return DiffChange(index, row.newLine ?: (lastNewLine + 1))
        if (row.type == DiffLineType.Removed) return DiffChange(index, lastNewLine + 1)
        val newLine = row.newLine
        if (newLine != null && newLine != 0) lastNewLine = newLine
    }
    return null
}

/**
 * One `@@` block of an edit, numbered as git numbers it: an empty range starts at the line before
 * it. [hidden] is the unchanged run folded away between the previous hunk (or the top) and this
 * one; [section] is git's default hunk context, the nearest line above that starts a declaration.
 */
data class DiffHunk(
    val oldStart: Int,
    val oldCount: Int,
    val newStart: Int,
    val newCount: Int,
    val lines: List<DiffLine>,
    val hidden: List<DiffLine> = emptyList(),
    val section: String? = null,
) {
    val header: String
        get() = "@@ -${hunkRange(oldStart, oldCount)} +${hunkRange(newStart, newCount)} @@" + section?.let { " $it" }.orEmpty()
}

private fun hunkRange(start: Int, count: Int) = if (count == 1) "$start" else "$start,$count"

/** The edit as git hunks with 3 lines of context; the same rows [diffLines] shows, split at its folds. */
fun diffHunks(oldText: String?, newText: String): List<DiffHunk> =
    DiffMemo.hunks.getOrPut(DiffKey(oldText, newText)) { computeDiffHunks(oldText, newText) }

private fun computeDiffHunks(oldText: String?, newText: String): List<DiffHunk> {
    val oldLines = splitLines(oldText ?: "")
    val ops = diffOps(oldLines, splitLines(newText))
    val near = BooleanArray(ops.size)
    for (k in ops.indices) {
        if (ops[k].type == OpType.Keep) continue
        for (c in maxOf(0, k - CONTEXT_LINES)..minOf(ops.size - 1, k + CONTEXT_LINES)) near[c] = true
    }
    val hunks = ArrayList<DiffHunk>()
    var hiddenFrom = 0
    var k = 0
    while (k < ops.size) {
        if (!near[k]) {
            k++
            continue
        }
        val start = k
        while (k < ops.size && near[k]) k++
        hunks += hunkOf(ops.subList(start, k), ops.subList(hiddenFrom, start), oldLines)
        hiddenFrom = k
    }
    return hunks
}

private fun hunkOf(ops: List<EditOp>, hidden: List<EditOp>, oldLines: List<String>): DiffHunk {
    val olds = ops.filter { it.type != OpType.Insert }
    val news = ops.filter { it.type != OpType.Remove }
    // An insert carries the count of old lines before it, a removal the count of new lines before it.
    val oldStart = olds.firstOrNull()?.oldIdx ?: ops.first().oldIdx
    val newStart = news.firstOrNull()?.newIdx ?: ops.first().newIdx
    return DiffHunk(
        oldStart = oldStart,
        oldCount = olds.size,
        newStart = newStart,
        newCount = news.size,
        lines = ops.map { it.toDiffLine() },
        hidden = hidden.map { it.toDiffLine() },
        section = sectionAbove(oldLines, if (olds.isEmpty()) oldStart else oldStart - 1),
    )
}

private fun EditOp.toDiffLine(): DiffLine = when (type) {
    OpType.Keep -> DiffLine(DiffLineType.Context, text, oldLine = oldIdx, newLine = newIdx)
    OpType.Remove -> DiffLine(DiffLineType.Removed, text, oldLine = oldIdx)
    OpType.Insert -> DiffLine(DiffLineType.Added, text, newLine = newIdx)
}

/** Git's default `funcname` rule: the last of the first [count] old lines that starts with a letter, `_` or `$`. */
private fun sectionAbove(oldLines: List<String>, count: Int): String? {
    for (i in count - 1 downTo 0) {
        val first = oldLines[i].firstOrNull() ?: continue
        if (first.isLetter() || first == '_' || first == '$') return oldLines[i].trimEnd()
    }
    return null
}
