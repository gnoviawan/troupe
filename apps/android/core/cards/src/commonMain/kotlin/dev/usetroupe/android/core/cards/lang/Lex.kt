package dev.usetroupe.android.core.cards.lang

internal enum class Tok {
    Newline, LParen, RParen, LBrack, RBrack, LBrace, RBrace, Comma, Colon, Equals, True, False, Null, Eof,
    Str, Num,

    /** A lowercase or `_` name: a reference. */
    Ident,

    /** An uppercase name: a component, or a reference. */
    Type,

    /** `$name`, with its `$`. */
    State,

    /** `@name`, without its `@`. */
    At,
    Dot, Plus, Minus, Star, Slash, Percent, EqEq, NotEq, Gt, Lt, Ge, Le, And, Or, Not, Question,
}

internal class Token(val kind: Tok, val text: String = "", val number: Double = 0.0)

private fun isWordStart(c: Char): Boolean = c in 'a'..'z' || c in 'A'..'Z' || c == '_'

internal fun isWord(c: Char): Boolean = isWordStart(c) || c in '0'..'9'

private fun isDigit(c: Char): Boolean = c in '0'..'9'

/** After one of these a `-` subtracts. */
private val VALUES = setOf(
    Tok.Num, Tok.Str, Tok.Ident, Tok.Type, Tok.RParen, Tok.RBrack, Tok.True, Tok.False, Tok.Null, Tok.State, Tok.At,
)

/** The tokens of [src] (spec 1.3), ending with [Tok.Eof]. A character that fits no rule is skipped. */
internal fun tokenize(src: String): List<Token> {
    val out = ArrayList<Token>()
    val n = src.length
    var i = 0
    fun take(kind: Tok, length: Int) {
        out += Token(kind)
        i += length
    }
    while (i < n) {
        val c = src[i]
        val next = if (i + 1 < n) src[i + 1] else '\u0000'
        when {
            c == ' ' || c == '\t' || c == '\r' -> i++
            c == '\n' -> take(Tok.Newline, 1)
            c == '(' -> take(Tok.LParen, 1)
            c == ')' -> take(Tok.RParen, 1)
            c == '[' -> take(Tok.LBrack, 1)
            c == ']' -> take(Tok.RBrack, 1)
            c == '{' -> take(Tok.LBrace, 1)
            c == '}' -> take(Tok.RBrace, 1)
            c == ',' -> take(Tok.Comma, 1)
            c == ':' -> take(Tok.Colon, 1)
            c == '.' -> take(Tok.Dot, 1)
            c == '?' -> take(Tok.Question, 1)
            c == '+' -> take(Tok.Plus, 1)
            c == '*' -> take(Tok.Star, 1)
            c == '%' -> take(Tok.Percent, 1)
            c == '=' -> if (next == '=') take(Tok.EqEq, 2) else take(Tok.Equals, 1)
            c == '!' -> if (next == '=') take(Tok.NotEq, 2) else take(Tok.Not, 1)
            c == '>' -> if (next == '=') take(Tok.Ge, 2) else take(Tok.Gt, 1)
            c == '<' -> if (next == '=') take(Tok.Le, 2) else take(Tok.Lt, 1)
            // One `&` or `|` means two.
            c == '&' -> take(Tok.And, if (next == '&') 2 else 1)
            c == '|' -> take(Tok.Or, if (next == '|') 2 else 1)
            c == '#' || (c == '/' && next == '/') -> i = src.indexOf('\n', i).let { if (it < 0) n else it }
            c == '/' -> take(Tok.Slash, 1)
            c == '"' -> {
                val start = i + 1
                i++
                var closed = false
                while (i < n && !closed) {
                    when (src[i]) {
                        '\\' -> i += 2
                        '"' -> {
                            closed = true
                            i++
                        }
                        else -> i++
                    }
                }
                i = minOf(i, n)
                out += Token(Tok.Str, quoted(src.substring(start, if (closed) i - 1 else i)))
            }
            c == '\'' -> {
                i++
                val text = StringBuilder()
                while (i < n && src[i] != '\'') {
                    if (src[i] == '\\') {
                        i++
                        if (i < n) {
                            text.append(
                                when (src[i]) {
                                    'n' -> '\n'
                                    't' -> '\t'
                                    else -> src[i]
                                },
                            )
                            i++
                        }
                    } else {
                        text.append(src[i++])
                    }
                }
                i = minOf(i + 1, n)
                out += Token(Tok.Str, text.toString())
            }
            c == '-' && (!isDigit(next) || (out.isNotEmpty() && out.last().kind in VALUES)) -> take(Tok.Minus, 1)
            isDigit(c) || c == '-' -> {
                val start = i
                i++
                while (i < n && isDigit(src[i])) i++
                if (i + 1 < n && src[i] == '.' && isDigit(src[i + 1])) {
                    i++
                    while (i < n && isDigit(src[i])) i++
                }
                if (i < n && (src[i] == 'e' || src[i] == 'E')) {
                    i++
                    if (i < n && (src[i] == '+' || src[i] == '-')) i++
                    while (i < n && isDigit(src[i])) i++
                }
                out += Token(Tok.Num, number = jsNumber(src.substring(start, i)))
            }
            (c == '$' || c == '@') && isWordStart(next) -> {
                val start = i
                i++
                while (i < n && isWord(src[i])) i++
                out += if (c == '$') Token(Tok.State, src.substring(start, i)) else Token(Tok.At, src.substring(start + 1, i))
            }
            isWordStart(c) -> {
                val start = i
                while (i < n && isWord(src[i])) i++
                out += when (val word = src.substring(start, i)) {
                    "true" -> Token(Tok.True)
                    "false" -> Token(Tok.False)
                    "null" -> Token(Tok.Null)
                    else -> Token(if (c in 'A'..'Z') Tok.Type else Tok.Ident, word)
                }
            }
            else -> i++
        }
    }
    out += Token(Tok.Eof)
    return out
}

/** The text between two double quotes, as `JSON.parse` reads it, or as written when JSON refuses it. */
private fun quoted(inner: String): String = if ('\\' in inner || inner.any { it < ' ' }) unescape(inner) ?: inner else inner

private fun unescape(text: String): String? {
    val out = StringBuilder(text.length)
    var i = 0
    while (i < text.length) {
        val c = text[i++]
        if (c < ' ') return null
        if (c != '\\') {
            out.append(c)
            continue
        }
        if (i == text.length) return null
        when (val e = text[i++]) {
            '"', '\\', '/' -> out.append(e)
            'b' -> out.append('\b')
            'f' -> out.append('\u000C')
            'n' -> out.append('\n')
            'r' -> out.append('\r')
            't' -> out.append('\t')
            'u' -> {
                if (i + 4 > text.length) return null
                val hex = text.substring(i, i + 4)
                if (!hex.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) return null
                out.append(hex.toInt(16).toChar())
                i += 4
            }
            else -> return null
        }
    }
    return wellFormed(out)
}

/** Half of a surrogate pair becomes U+FFFD. */
internal fun wellFormed(text: CharSequence): String {
    val out = StringBuilder(text.length)
    var i = 0
    while (i < text.length) {
        val c = text[i++]
        when {
            !c.isSurrogate() -> out.append(c)
            c.isHighSurrogate() && i < text.length && text[i].isLowSurrogate() -> out.append(c).append(text[i++])
            else -> out.append('\uFFFD')
        }
    }
    return out.toString()
}
