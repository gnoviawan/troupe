package dev.usetroupe.android.feature.chat.transcript.markdown

/** A formula of a text: its TeX in `[from, to)`, and where the text goes on. */
internal data class MathAt(val from: Int, val to: Int, val end: Int, val display: Boolean)

/**
 * The formula that opens at [i]: `$..$`, `\(..\)`, `$$..$$` or `\[..\]`. A dollar sign is one only
 * where it cannot be money or a shell's variable: no space just inside, no letter or digit just
 * outside, and the next dollar closes it.
 */
internal fun mathAt(s: String, i: Int, to: Int): MathAt? = when {
    s[i] == '\\' && i + 1 < to && s[i + 1] == '(' -> closed(s, i, to, "\\)", display = false)
    s[i] == '\\' && i + 1 < to && s[i + 1] == '[' -> closed(s, i, to, "\\]", display = true)
    s[i] != '$' || (i > 0 && s[i - 1] == '$') -> null
    dollars(s, i, to) == 2 -> closed(s, i, to, "$$", display = true)
    dollars(s, i, to) == 1 && (i == 0 || !s[i - 1].isWord()) -> closed(s, i, to, "$", display = false)?.takeIf {
        // A command whose backslash a string swallowed leaves a tab here, not a space.
        val tex = repairedTex(s.substring(it.from, it.to))
        !tex.first().isWhitespace() && !tex.last().isWhitespace() && (it.end >= s.length || !s[it.end].isWord())
    }
    else -> null
}

private fun Char.isWord() = isLetterOrDigit() || this == '_'

private fun dollars(s: String, i: Int, to: Int): Int {
    var k = i
    while (k < to && s[k] == '$') k++
    return k - i
}

private fun closed(s: String, i: Int, to: Int, close: String, display: Boolean): MathAt? {
    val from = i + close.length
    var k = from
    while (k < to) {
        when {
            s.startsWith(close, k) && k + close.length <= to -> {
                val more = close[0] == '$' && dollars(s, k, to) != close.length
                return if (more || s.substring(from, k).isBlank()) null else MathAt(from, k, k + close.length, display)
            }
            s[k] == '\\' -> k += 2
            s[k] == '`' && close == "$" -> return null
            else -> k++
        }
    }
    return null
}

/** The lines that a formula takes from [start] on, when one opens there on its own. It ends before an empty line. */
internal fun mathLines(lines: List<String>, start: Int): Int? {
    val first = lines[start].trimStart()
    if (indentOf(lines[start]) > 3 || !(first.startsWith("$$") || first.startsWith("\\["))) return null
    val text = StringBuilder()
    for (n in start until lines.size) {
        if (lines[n].isBlank()) return null
        if (n > start) text.append('\n')
        text.append(lines[n].trimStart())
        val formula = mathAt(text.toString(), 0, text.length)
        if (formula != null) return if (text.substring(formula.end).isBlank()) n - start + 1 else null
        if (text.length > Formulas.LONGEST) return null
    }
    return null
}

/** The commands whose first letter a string's `\t`, `\n` or `\r` swallows (Rune's `formulas.rs`). */
private val SwallowedCommands = setOf(
    "times", "theta", "tau", "text", "to", "tan", "tanh", "top", "triangle", "tilde", "tfrac", "textbf", "textit", "textrm", "therefore",
    "nu", "ne", "neq", "nabla", "not", "neg", "ni", "notin", "nleq", "ngeq", "nmid", "nexists", "nearrow", "nwarrow", "natural",
    "rho", "right", "rangle", "rightarrow", "rfloor", "rceil", "rvert", "rVert",
)

private val RowEnd = Regex("""\\\\[ \t]*$""")

/**
 * [tex] with the commands put back that a program written with one backslash lost: its string reads
 * `\frac` as a form feed and "rac", and `\times` as a tab and "imes".
 */
internal fun repairedTex(tex: String): String {
    if (tex.none { it in "\u000C\b\t\n\r" }) return tex
    fun String.commandAt(letter: Char, at: Int): Boolean {
        var end = at
        while (end < length && (this[end] in 'a'..'z' || this[end] in 'A'..'Z')) end++
        return letter + substring(at, end) in SwallowedCommands
    }
    val broken = tex.any { it == '\u000C' || it == '\b' } || tex.indices.any { tex[it] == '\t' && tex.commandAt('t', it + 1) }
    val read = tex.replace("\u000C", "\\f").replace("\b", "\\b")
    return buildString {
        read.forEachIndexed { at, c ->
            // A line break after `\\` is a real one, and so is one in a formula that lost nothing else.
            fun afterRow() = RowEnd.containsMatchIn(read.substring(0, at))
            val letter = when (c) {
                '\t' -> 't'
                '\n' -> 'n'.takeIf { !afterRow() && (broken || at == 0 || read[at - 1] == ' ' || read[at - 1] == '\t') }
                '\r' -> 'r'.takeIf { !afterRow() }
                else -> null
            }
            if (letter != null && read.commandAt(letter, at + 1)) append('\\').append(letter) else append(c)
        }
    }
}
