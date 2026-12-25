package dev.usetroupe.android.feature.chat.composer

/** [a] then [b] with one space between them; punctuation that opens [b] stays on [a]'s last word. */
internal fun joinWords(a: String, b: String): String {
    val before = a.trim()
    val after = b.trim()
    return when {
        before.isEmpty() -> after
        after.isEmpty() -> before
        after.first() in ".,!?;:" -> before + after
        else -> "$before $after"
    }
}

/** Fewer settled words than this may open the next sentence by chance, so a partial keeps them. */
private const val PARTIAL_REPEAT_MIN = 3

/** What the partial [heard] adds to [segments], for a recognizer whose partials cover the whole session. */
internal fun newInPartial(segments: List<String>, heard: String): String =
    afterSegments(segments, heard, atLeast = PARTIAL_REPEAT_MIN)

/**
 * What the final [heard] adds to [segments]. A session's result covers everything since it opened
 * (`RecognitionListener.onResults`), so words already settled as segments are not repeated.
 */
internal fun newInResult(segments: List<String>, heard: String): String = when {
    segments.isEmpty() -> heard
    spoken(heard) == spoken(segments.last()) -> ""
    else -> afterSegments(segments, heard, atLeast = 1)
}

private fun afterSegments(segments: List<String>, heard: String, atLeast: Int): String {
    val settled = segments.flatMap(::spoken)
    val words = heard.split(Whitespace).filter { it.isNotEmpty() }
    val repeats = settled.size >= atLeast && words.map(::bare).take(settled.size) == settled
    return if (repeats) words.drop(settled.size).joinToString(" ") else heard
}

private val Whitespace = Regex("\\s+")

private fun spoken(text: String): List<String> = text.split(Whitespace).filter { it.isNotEmpty() }.map(::bare)

/** A word without the case and punctuation the recognizer's formatting changes between results. */
private fun bare(word: String): String = word.filter(Char::isLetterOrDigit).lowercase()
