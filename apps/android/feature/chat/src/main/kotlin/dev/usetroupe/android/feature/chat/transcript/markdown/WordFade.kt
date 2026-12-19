package dev.usetroupe.android.feature.chat.transcript.markdown

import androidx.compose.animation.core.CubicBezierEasing

/**
 * The streaming word fade (`chat-agent-prose.tsx:97-103`, `chat-markdown-word.tsx:12-42`): each
 * word that arrives while a reply streams fades opacity 0 -> 1 over 350ms on
 * `cubic-bezier(0.22, 1, 0.36, 1)`, 12ms after the previous new word, the delay capped at 320ms.
 * A word keeps the timing it got when it arrived, so a later commit never restarts its fade.
 */
object WordFade {
    const val DURATION_MS = 350L
    const val STAGGER_MS = 12L
    const val MAX_DELAY_MS = 320L
    val Easing = CubicBezierEasing(0.22f, 1f, 0.36f, 1f)

    /** A word `[start, end)` of the rendered text that starts fading at [startMs]. */
    data class Word(val start: Int, val end: Int, val startMs: Long)

    /**
     * The words of [text] past the [settled] prefix length, scheduled from [nowMs]. Whitespace
     * between words is not a word. A word cut by [settled] counts from [settled].
     */
    fun schedule(text: String, settled: Int, nowMs: Long): List<Word> {
        val out = ArrayList<Word>()
        var i = settled.coerceIn(0, text.length)
        var index = 0
        while (i < text.length) {
            while (i < text.length && text[i].isWhitespace()) i++
            if (i >= text.length) break
            val start = i
            while (i < text.length && !text[i].isWhitespace()) i++
            val delay = minOf(index * STAGGER_MS, MAX_DELAY_MS)
            out.add(Word(start, i, nowMs + delay))
            index++
        }
        return out
    }

    /** Length of the common prefix of [old] and [new]: text past it is new. */
    fun settledLength(old: String, new: String): Int {
        val max = minOf(old.length, new.length)
        var i = 0
        while (i < max && old[i] == new[i]) i++
        return i
    }

    /** Opacity of [word] at [nowMs]. */
    fun alpha(word: Word, nowMs: Long): Float {
        val t = (nowMs - word.startMs).toFloat() / DURATION_MS
        return when {
            t <= 0f -> 0f
            t >= 1f -> 1f
            else -> Easing.transform(t)
        }
    }

    /** True once every word has finished fading. */
    fun finished(words: List<Word>, nowMs: Long): Boolean = words.all { nowMs >= it.startMs + DURATION_MS }
}
