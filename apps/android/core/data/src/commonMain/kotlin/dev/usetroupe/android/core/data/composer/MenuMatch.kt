package dev.usetroupe.android.core.data.composer

import kotlin.math.pow

/** [value] with how well it matches a menu's filter; a higher [score] ranks higher. */
data class Scored<out T>(val value: T, val score: Double)

/**
 * The [entries] that match [filter], best first, ties in list order (`menu-match.ts`
 * `rankByFields`, and `rank_by` in `apps/rune/crates/ui/src/composer/menu.rs`). A fuzzy hit on one
 * of the [names] scores above 0. A plain substring of the [detail] scores 0, below every name hit.
 * A blank filter keeps every entry at 0, so the list order stands.
 */
fun <T> rankByFields(entries: List<T>, filter: String, names: (T) -> List<String>, detail: (T) -> String = { "" }): List<Scored<T>> {
    val query = filter.trim()
    if (query.isEmpty()) return entries.map { Scored(it, 0.0) }
    return entries.mapNotNull { entry ->
        val name = names(entry).maxOf { commandScore(it, query) }
        if (name > 0.0 || detail(entry).contains(query, ignoreCase = true)) Scored(entry, name) else null
    }.sortedByDescending { it.score }
}

/**
 * How well [search] fuzzy-matches [value]: 0 is no match and 1 the same text. The same scores as
 * `command_score` in `crates/troupe-fuzzy/src/lib.rs`, which ranks the desktop's menus: letters in
 * order, a jump to a word start costs little, and a space and a dash are the same letter.
 */
fun commandScore(value: String, search: String): Double =
    // One letter of the value answers at most two of the search (a swapped pair), so a pasted text is no match.
    if (search.length > value.length * 2) 0.0 else CommandScorer(value, search).score(0, 0)

/** Every space or dash as a space, the length kept. */
internal fun foldSpaces(text: String): String = buildString(text.length) { text.forEach { append(if (it.isSpace) ' ' else it) } }

private val Char.isSpace: Boolean get() = isWhitespace() || this == '-'

private val Char.isGap: Boolean get() = this in "\\/_+.#\"@[({&"

private class CommandScorer(private val value: String, private val search: String) {
    private val lowerValue = foldSpaces(value).lowerEach()
    private val lowerSearch = foldSpaces(search).lowerEach()

    /** Scores by value index, then search index; NaN is not scored yet. */
    private val memo = DoubleArray((value.length + 1) * (search.length + 1)) { Double.NaN }

    /** The best score of the search from [searchAt] on, in the value from [valueAt] on. */
    fun score(valueAt: Int, searchAt: Int): Double {
        if (searchAt == search.length) return if (valueAt == value.length) 1.0 else NOT_COMPLETE
        val slot = valueAt * (search.length + 1) + searchAt
        if (!memo[slot].isNaN()) return memo[slot]
        val wanted = lowerSearch[searchAt]
        val next = lowerSearch.getOrNull(searchAt + 1)
        var high = 0.0
        var at = lowerValue.indexOf(wanted, valueAt)
        while (at >= 0) {
            var score = score(at + 1, searchAt + 1)
            if (score > high) {
                score *= jump(valueAt, at)
                if (value[at] != search[searchAt]) score *= CASE_MISMATCH
            }
            if (next != null) {
                val previous = lowerValue.getOrNull(at - 1)
                if ((score < TRANSPOSITION && previous == next) || (next == wanted && previous != wanted)) {
                    score = maxOf(score, score(at + 1, searchAt + 2) * TRANSPOSITION)
                }
            }
            high = maxOf(high, score)
            at = lowerValue.indexOf(wanted, at + 1)
        }
        memo[slot] = high
        return high
    }

    /** What going on at [to] costs when the last matched letter ended at [from]. */
    private fun jump(from: Int, to: Int): Double {
        if (to == from) return 1.0
        val before = value[to - 1]
        val skipped = value.substring(from, to - 1)
        return when {
            before.isGap -> NON_SPACE_WORD_JUMP * penalty(from, skipped.count { it.isGap })
            before.isSpace -> SPACE_WORD_JUMP * penalty(from, skipped.count { it.isSpace })
            else -> CHARACTER_JUMP * penalty(from, to - from)
        }
    }

    /** Letters skipped before the first match cost nothing more than the jump. */
    private fun penalty(from: Int, count: Int): Double = if (from == 0) 1.0 else SKIPPED.pow(count)

    private fun String.lowerEach(): String = buildString(length) { this@lowerEach.forEach { append(it.lowercaseChar()) } }

    private companion object {
        const val SPACE_WORD_JUMP = 0.9
        const val NON_SPACE_WORD_JUMP = 0.8
        const val CHARACTER_JUMP = 0.17
        const val TRANSPOSITION = 0.1
        const val SKIPPED = 0.999
        const val CASE_MISMATCH = 0.9999
        const val NOT_COMPLETE = 0.99
    }
}
