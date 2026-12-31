package dev.usetroupe.android.feature.chat.transcript.highlight

/**
 * The token roles of the PWA's syntax theme (`lib/themes/syntax-shiki.ts:19-128`), coloured by
 * `TERMUL_DARK_SYNTAX` / `TERMUL_LIGHT_SYNTAX` (`lib/themes/termul-syntax.ts`).
 */
enum class SyntaxRole {
    Plain, Comment, Keyword, Constant, String, Number, Function, Type, Definition,
    Property, Tag, Attribute, Operator, Punctuation, Heading, Link,
}

/** A coloured range `[start, end)` of the source. Ranges are sorted and never overlap. */
data class SyntaxSpan(val start: Int, val end: Int, val role: SyntaxRole)

/**
 * A small grammar-based highlighter: one linear pass per language family. It approximates the
 * PWA's Shiki grammars with the same role set; it never backtracks, so it is cheap enough to run on
 * every streaming commit.
 */
object SyntaxHighlighter {
    private val PLAIN = setOf("text", "txt", "plain", "plaintext")

    /** `text`/`txt`/`plain`/`plaintext` and no language are never highlighted (`chat-code-plugin.ts:5,17`). */
    fun isPlain(language: String?): Boolean {
        val l = language?.trim()?.lowercase()
        return l.isNullOrEmpty() || l in PLAIN
    }

    /** Spans for [code] in [language]; empty for a plain or unknown language. */
    fun highlight(code: String, language: String?): List<SyntaxSpan> {
        if (isPlain(language) || code.isEmpty()) return emptyList()
        val spec = Languages.forName(language!!.trim().lowercase()) ?: return emptyList()
        val sink = SpanSink(code.length)
        val lexer = Lexer(code, sink)
        when (spec.kind) {
            LexKind.Code -> lexer.code(spec, 0, code.length)
            LexKind.Json -> lexer.json(spec)
            LexKind.Yaml -> lexer.yaml()
            LexKind.Toml -> lexer.toml()
            LexKind.Css -> lexer.css()
            LexKind.Markup -> lexer.markup()
            LexKind.Diff -> lexer.diff()
            LexKind.Markdown -> lexer.markdown()
        }
        return sink.spans()
    }
}

internal class SpanSink(private val length: Int) {
    private val out = ArrayList<SyntaxSpan>()

    fun add(start: Int, end: Int, role: SyntaxRole) {
        if (role == SyntaxRole.Plain) return
        val s = start.coerceIn(0, length)
        val e = end.coerceIn(0, length)
        if (e <= s) return
        val last = out.lastOrNull()
        if (last != null && s < last.end) return
        if (last != null && last.role == role && last.end == s) {
            out[out.size - 1] = SyntaxSpan(last.start, e, role)
        } else {
            out.add(SyntaxSpan(s, e, role))
        }
    }

    fun spans(): List<SyntaxSpan> = out
}

private const val OPERATORS = "+-*/=<>!&|?:%^~"
private const val PUNCTUATION = "{}[]();,."

private class Lexer(private val src: String, private val sink: SpanSink) {
    private val n = src.length

    private fun lineEnd(from: Int): Int {
        val nl = src.indexOf('\n', from)
        return if (nl < 0) n else nl
    }

    private fun isIdentStart(c: Char, spec: LangSpec): Boolean =
        c.isLetter() || c == '_' || (spec.dollarIdent && c == '$')

    private fun isIdentPart(c: Char, spec: LangSpec): Boolean =
        c.isLetterOrDigit() || c == '_' || (spec.dollarIdent && c == '$')

    private fun commentAt(spec: LangSpec, i: Int): Boolean =
        spec.lineComments.any { src.startsWith(it, i) } ||
            (spec.blockComment != null && src.startsWith(spec.blockComment.first, i))

    /** Generic C-like lexer over `[from, to)`. */
    fun code(spec: LangSpec, from: Int, to: Int) {
        var i = from
        var prev = ' '
        var lineStart = true
        while (i < to) {
            val c = src[i]
            if (c == '\n') {
                lineStart = true
                i++
                continue
            }
            if (c == ' ' || c == '\t' || c == '\r') {
                i++
                continue
            }
            val atLineStart = lineStart
            lineStart = false

            val lineComment = spec.lineComments.firstOrNull { src.startsWith(it, i) }
            if (lineComment != null) {
                val e = minOf(lineEnd(i), to)
                sink.add(i, e, SyntaxRole.Comment)
                i = e
                continue
            }
            val block = spec.blockComment
            if (block != null && src.startsWith(block.first, i)) {
                val close = src.indexOf(block.second, i + block.first.length)
                val e = if (close < 0 || close + block.second.length > to) to else close + block.second.length
                sink.add(i, e, SyntaxRole.Comment)
                i = e
                continue
            }
            if (spec.preprocessor && atLineStart && c == '#') {
                var e = i + 1
                while (e < to && src[e].isLetter()) e++
                sink.add(i, e, SyntaxRole.Keyword)
                prev = src[e - 1]
                i = e
                continue
            }
            if (spec.tripleQuotes && (src.startsWith("\"\"\"", i) || (!spec.charLiterals && spec.quotes.contains('\'') && src.startsWith("'''", i)))) {
                val delim = src.substring(i, i + 3)
                val close = src.indexOf(delim, i + 3)
                val e = if (close < 0 || close + 3 > to) to else close + 3
                sink.add(i, e, SyntaxRole.String)
                prev = '"'
                i = e
                continue
            }
            if (spec.multilineQuotes.indexOf(c) >= 0) {
                val e = template(spec, i, to, c)
                prev = c
                i = e
                continue
            }
            if (spec.quotes.indexOf(c) >= 0) {
                if (c == '\'' && spec.charLiterals) {
                    val e = charLiteralEnd(i, to)
                    if (e > 0) {
                        sink.add(i, e, SyntaxRole.String)
                        prev = '\''
                        i = e
                    } else {
                        prev = c
                        i++
                    }
                    continue
                }
                val e = stringEnd(i, to, c, multiline = false)
                sink.add(i, e, SyntaxRole.String)
                prev = c
                i = e
                continue
            }
            if (c in '0'..'9' || (c == '.' && i + 1 < to && src[i + 1] in '0'..'9' && !isIdentPart(prev, spec))) {
                val e = numberEnd(i, to)
                sink.add(i, e, SyntaxRole.Number)
                prev = '0'
                i = e
                continue
            }
            if (spec.shellVars && c == '$') {
                var e = i + 1
                if (e < to && src[e] == '{') {
                    val close = src.indexOf('}', e)
                    e = if (close < 0 || close >= to) minOf(lineEnd(i), to) else close + 1
                } else {
                    while (e < to && (src[e].isLetterOrDigit() || src[e] == '_')) e++
                }
                if (e > i + 1) sink.add(i, e, SyntaxRole.Property)
                prev = src[e - 1]
                i = e
                continue
            }
            if (isIdentStart(c, spec)) {
                var e = i + 1
                while (e < to && isIdentPart(src[e], spec)) e++
                val word = src.substring(i, e)
                val key = if (spec.caseInsensitive) word.lowercase() else word
                val afterMember = prev == '.'
                val next = if (e < to) src[e] else ' '
                val isCall = next == '(' || (spec.macroBang && next == '!' && e + 1 < to && src[e + 1] == '(')
                val role = when {
                    !afterMember && key in spec.keywords -> SyntaxRole.Keyword
                    key in spec.constants -> SyntaxRole.Constant
                    afterMember && isCall -> SyntaxRole.Function
                    spec.typeCaps && word[0].isUpperCase() -> SyntaxRole.Type
                    isCall -> SyntaxRole.Function
                    else -> SyntaxRole.Plain
                }
                val end = if (role == SyntaxRole.Function && spec.macroBang && next == '!') e + 1 else e
                sink.add(i, end, role)
                prev = src[end - 1]
                i = end
                continue
            }
            if (OPERATORS.indexOf(c) >= 0) {
                var e = i + 1
                while (e < to && OPERATORS.indexOf(src[e]) >= 0 && !commentAt(spec, e)) e++
                sink.add(i, e, SyntaxRole.Operator)
                prev = src[e - 1]
                i = e
                continue
            }
            if (PUNCTUATION.indexOf(c) >= 0) {
                sink.add(i, i + 1, SyntaxRole.Punctuation)
                prev = c
                i++
                continue
            }
            prev = c
            i++
        }
    }

    /** A string closed by [quote], honouring backslash escapes; an unclosed one ends at the line end (or [to]). */
    private fun stringEnd(start: Int, to: Int, quote: Char, multiline: Boolean): Int {
        var j = start + 1
        while (j < to) {
            val ch = src[j]
            if (ch == '\\') {
                j += 2
                continue
            }
            if (ch == quote) return j + 1
            if (ch == '\n' && !multiline) return j
            j++
        }
        return to
    }

    /** A multi-line string; with template interpolation, `${...}` is left unhighlighted. */
    private fun template(spec: LangSpec, start: Int, to: Int, quote: Char): Int {
        var segment = start
        var j = start + 1
        while (j < to) {
            val ch = src[j]
            if (ch == '\\') {
                j += 2
                continue
            }
            if (ch == quote) {
                sink.add(segment, j + 1, SyntaxRole.String)
                return j + 1
            }
            if (spec.templateInterpolation && ch == '$' && j + 1 < to && src[j + 1] == '{') {
                sink.add(segment, j, SyntaxRole.String)
                var depth = 0
                var k = j + 1
                while (k < to) {
                    if (src[k] == '{') depth++
                    if (src[k] == '}') {
                        depth--
                        if (depth == 0) break
                    }
                    k++
                }
                if (k >= to) return to
                j = k + 1
                segment = j
                continue
            }
            j++
        }
        sink.add(segment, to, SyntaxRole.String)
        return to
    }

    /** End of a char literal at [start], or -1 when `'` does not start one. */
    private fun charLiteralEnd(start: Int, to: Int): Int {
        if (start + 2 >= to) return -1
        if (src[start + 1] == '\\') {
            var k = start + 2
            while (k < to && k < start + 12 && src[k] != '\'' && src[k] != '\n') k++
            return if (k < to && src[k] == '\'') k + 1 else -1
        }
        if (src[start + 1] != '\n' && src[start + 1] != '\'' && src[start + 2] == '\'') return start + 3
        return -1
    }

    private fun numberEnd(start: Int, to: Int): Int {
        var j = start
        val hex = start + 1 < to && src[start] == '0' && (src[start + 1] == 'x' || src[start + 1] == 'X')
        while (j < to) {
            val ch = src[j]
            if (ch.isLetterOrDigit() || ch == '_') {
                if (!hex && (ch == 'e' || ch == 'E') && j + 1 < to && (src[j + 1] == '+' || src[j + 1] == '-')) {
                    j += 2
                    continue
                }
                j++
            } else if (ch == '.' && j + 1 < to && src[j + 1] in '0'..'9') {
                j++
            } else {
                break
            }
        }
        return maxOf(j, start + 1)
    }

    fun json(spec: LangSpec) {
        var i = 0
        while (i < n) {
            val c = src[i]
            when {
                c == '"' -> {
                    val e = stringEnd(i, n, '"', multiline = false)
                    var k = e
                    while (k < n && (src[k] == ' ' || src[k] == '\t')) k++
                    sink.add(i, e, if (k < n && src[k] == ':') SyntaxRole.Property else SyntaxRole.String)
                    i = e
                }
                src.startsWith("//", i) -> {
                    val e = lineEnd(i)
                    sink.add(i, e, SyntaxRole.Comment)
                    i = e
                }
                src.startsWith("/*", i) -> {
                    val close = src.indexOf("*/", i + 2)
                    val e = if (close < 0) n else close + 2
                    sink.add(i, e, SyntaxRole.Comment)
                    i = e
                }
                c == '-' || c in '0'..'9' -> {
                    val e = numberEnd(i, n)
                    sink.add(i, e, SyntaxRole.Number)
                    i = e
                }
                c.isLetter() -> {
                    var e = i + 1
                    while (e < n && src[e].isLetter()) e++
                    if (src.substring(i, e) in spec.constants) sink.add(i, e, SyntaxRole.Constant)
                    i = e
                }
                c == ':' -> {
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                PUNCTUATION.indexOf(c) >= 0 -> {
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                else -> i++
            }
        }
    }

    /** `key: value` lines, `- ` items and `#` comments. Plain scalars are strings, as in Shiki's grammar. */
    fun yaml() {
        var lineStart = 0
        while (lineStart < n) {
            val end = lineEnd(lineStart)
            var p = lineStart
            while (p < end && src[p] == ' ') p++
            if (p < end && src[p] == '#') {
                sink.add(p, end, SyntaxRole.Comment)
            } else if (src.startsWith("---", p) || src.startsWith("...", p)) {
                sink.add(p, minOf(p + 3, end), SyntaxRole.Punctuation)
            } else {
                if (p < end && src[p] == '-' && (p + 1 == end || src[p + 1] == ' ')) {
                    sink.add(p, p + 1, SyntaxRole.Punctuation)
                    p++
                    while (p < end && src[p] == ' ') p++
                }
                val colon = yamlKeyColon(p, end)
                if (colon >= 0) {
                    sink.add(p, colon, SyntaxRole.Property)
                    sink.add(colon, colon + 1, SyntaxRole.Punctuation)
                    scalar(colon + 1, end)
                } else {
                    scalar(p, end)
                }
            }
            lineStart = end + 1
        }
    }

    /** The colon ending a plain `key:` (followed by a space or the line end) at [from], or -1. */
    private fun yamlKeyColon(from: Int, end: Int): Int {
        if (from >= end) return -1
        val first = src[from]
        if (first == '"' || first == '\'') {
            val close = src.indexOf(first, from + 1)
            if (close < 0 || close >= end) return -1
            val colon = close + 1
            return if (colon < end && src[colon] == ':' && (colon + 1 == end || src[colon + 1] == ' ')) colon else -1
        }
        if (first == '#' || first == '[' || first == '{' || first == '|' || first == '>') return -1
        var k = from
        while (k < end) {
            val ch = src[k]
            if (ch == '#' && k > from && src[k - 1] == ' ') return -1
            if (ch == ':' && (k + 1 == end || src[k + 1] == ' ')) return if (k > from) k else -1
            k++
        }
        return -1
    }

    /** A YAML or TOML scalar from [from] to the line end, with a trailing ` #` comment. */
    private fun scalar(from: Int, end: Int) {
        var p = from
        while (p < end && src[p] == ' ') p++
        if (p >= end) return
        val c = src[p]
        if (c == '"' || c == '\'' || c == '[' || c == '{' || c == '#') {
            code(Languages.VALUE, p, end)
            return
        }
        var commentAt = -1
        var k = p
        while (k < end) {
            if (src[k] == '#' && src[k - 1] == ' ') {
                commentAt = k
                break
            }
            k++
        }
        var valueEnd = if (commentAt < 0) end else commentAt
        while (valueEnd > p && src[valueEnd - 1] == ' ') valueEnd--
        val value = src.substring(p, valueEnd)
        val role = when {
            value in Languages.VALUE.constants -> SyntaxRole.Constant
            value.toDoubleOrNull() != null -> SyntaxRole.Number
            value == "|" || value == ">" || value == "|-" || value == ">-" -> SyntaxRole.Punctuation
            else -> SyntaxRole.String
        }
        sink.add(p, valueEnd, role)
        if (commentAt >= 0) sink.add(commentAt, end, SyntaxRole.Comment)
    }

    fun toml() {
        var lineStart = 0
        while (lineStart < n) {
            val end = lineEnd(lineStart)
            var p = lineStart
            while (p < end && (src[p] == ' ' || src[p] == '\t')) p++
            if (p < end && src[p] == '#') {
                sink.add(p, end, SyntaxRole.Comment)
            } else if (p < end && src[p] == '[') {
                val close = src.indexOf(']', p)
                val e = if (close < 0 || close >= end) end else close + 1
                sink.add(p, e, SyntaxRole.Type)
            } else {
                val eq = src.indexOf('=', p)
                if (eq in p until end) {
                    var keyEnd = eq
                    while (keyEnd > p && src[keyEnd - 1] == ' ') keyEnd--
                    sink.add(p, keyEnd, SyntaxRole.Property)
                    sink.add(eq, eq + 1, SyntaxRole.Operator)
                    code(Languages.VALUE, eq + 1, end)
                }
            }
            lineStart = end + 1
        }
    }

    fun css() {
        var i = 0
        var depth = 0
        while (i < n) {
            val c = src[i]
            when {
                src.startsWith("/*", i) -> {
                    val close = src.indexOf("*/", i + 2)
                    val e = if (close < 0) n else close + 2
                    sink.add(i, e, SyntaxRole.Comment)
                    i = e
                }
                c == '"' || c == '\'' -> {
                    val e = stringEnd(i, n, c, multiline = false)
                    sink.add(i, e, SyntaxRole.String)
                    i = e
                }
                c == '{' -> {
                    depth++
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                c == '}' -> {
                    if (depth > 0) depth--
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                c == '@' -> {
                    val e = cssIdentEnd(i + 1)
                    sink.add(i, e, SyntaxRole.Keyword)
                    i = maxOf(e, i + 1)
                }
                c == '!' && src.startsWith("!important", i) -> {
                    sink.add(i, i + 10, SyntaxRole.Keyword)
                    i += 10
                }
                depth == 0 && (c == '.' || c == '#' || c == ':') -> {
                    var s = i + 1
                    if (c == ':' && s < n && src[s] == ':') s++
                    val e = cssIdentEnd(s)
                    if (e > s) sink.add(i, e, SyntaxRole.Attribute)
                    i = maxOf(e, i + 1)
                }
                depth > 0 && c == '#' -> {
                    val e = cssIdentEnd(i + 1)
                    sink.add(i, e, SyntaxRole.Number)
                    i = maxOf(e, i + 1)
                }
                c in '0'..'9' || ((c == '-' || c == '.') && i + 1 < n && src[i + 1] in '0'..'9') -> {
                    var e = i + 1
                    while (e < n && (src[e].isLetterOrDigit() || src[e] == '.' || src[e] == '%')) e++
                    sink.add(i, e, SyntaxRole.Number)
                    i = e
                }
                c.isLetter() || c == '-' || c == '_' -> {
                    val e = cssIdentEnd(i)
                    var k = e
                    while (k < n && src[k] == ' ') k++
                    val role = when {
                        depth == 0 -> SyntaxRole.Tag
                        k < n && src[k] == '(' -> SyntaxRole.Function
                        k < n && src[k] == ':' -> SyntaxRole.Property
                        else -> SyntaxRole.Plain
                    }
                    sink.add(i, e, role)
                    i = maxOf(e, i + 1)
                }
                c == ';' || c == ',' || c == '(' || c == ')' || c == ':' -> {
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                else -> i++
            }
        }
    }

    private fun cssIdentEnd(from: Int): Int {
        var e = from
        while (e < n && (src[e].isLetterOrDigit() || src[e] == '-' || src[e] == '_')) e++
        return e
    }

    fun markup() {
        var i = 0
        while (i < n) {
            val c = src[i]
            if (src.startsWith("<!--", i)) {
                val close = src.indexOf("-->", i + 4)
                val e = if (close < 0) n else close + 3
                sink.add(i, e, SyntaxRole.Comment)
                i = e
                continue
            }
            if (c == '<' && i + 1 < n && (src[i + 1].isLetter() || src[i + 1] == '/' || src[i + 1] == '!' || src[i + 1] == '?')) {
                i = tag(i)
                continue
            }
            if (c == '&') {
                var e = i + 1
                while (e < n && e < i + 12 && (src[e].isLetterOrDigit() || src[e] == '#')) e++
                if (e < n && src[e] == ';' && e > i + 1) {
                    sink.add(i, e + 1, SyntaxRole.Constant)
                    i = e + 1
                    continue
                }
            }
            i++
        }
    }

    /** A tag from its `<` to its `>`: name, attributes, values. Returns the index after it. */
    private fun tag(start: Int): Int {
        var i = start + 1
        var punctEnd = i
        if (src[i] == '/' || src[i] == '?') punctEnd = i + 1
        sink.add(start, punctEnd, SyntaxRole.Punctuation)
        i = punctEnd
        var e = i
        while (e < n && (src[e].isLetterOrDigit() || src[e] == '-' || src[e] == ':' || src[e] == '.' || src[e] == '!' || src[e] == '_')) e++
        sink.add(i, e, if (i < n && src[i] == '!') SyntaxRole.Keyword else SyntaxRole.Tag)
        i = e
        while (i < n) {
            val c = src[i]
            when {
                c == '>' -> {
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    return i + 1
                }
                c == '/' || c == '?' -> {
                    sink.add(i, i + 1, SyntaxRole.Punctuation)
                    i++
                }
                c == '=' -> {
                    sink.add(i, i + 1, SyntaxRole.Operator)
                    i++
                }
                c == '"' || c == '\'' -> {
                    val close = src.indexOf(c, i + 1)
                    val end = if (close < 0) n else close + 1
                    sink.add(i, end, SyntaxRole.String)
                    i = end
                }
                c.isWhitespace() -> i++
                c == '<' -> return i
                else -> {
                    var k = i
                    while (k < n && !src[k].isWhitespace() && src[k] != '=' && src[k] != '>' && src[k] != '/' && src[k] != '"' && src[k] != '\'' && src[k] != '<') k++
                    if (k == i) k = i + 1
                    val before = if (i > 0) src[i - 1] else ' '
                    sink.add(i, k, if (before == '=') SyntaxRole.String else SyntaxRole.Attribute)
                    i = k
                }
            }
        }
        return n
    }

    fun diff() {
        var lineStart = 0
        while (lineStart < n) {
            val end = lineEnd(lineStart)
            val role = when {
                src.startsWith("+++", lineStart) || src.startsWith("---", lineStart) -> SyntaxRole.Keyword
                src.startsWith("@@", lineStart) -> SyntaxRole.Function
                src.startsWith("+", lineStart) -> SyntaxRole.String
                src.startsWith("-", lineStart) -> SyntaxRole.Keyword
                src.startsWith("diff ", lineStart) || src.startsWith("index ", lineStart) -> SyntaxRole.Comment
                else -> SyntaxRole.Plain
            }
            sink.add(lineStart, end, role)
            lineStart = end + 1
        }
    }

    fun markdown() {
        var lineStart = 0
        var inFence = false
        while (lineStart < n) {
            val end = lineEnd(lineStart)
            var p = lineStart
            while (p < end && src[p] == ' ') p++
            when {
                src.startsWith("```", p) || src.startsWith("~~~", p) -> {
                    inFence = !inFence
                    sink.add(p, end, SyntaxRole.String)
                }
                inFence -> sink.add(lineStart, end, SyntaxRole.String)
                p < end && src[p] == '#' -> sink.add(p, end, SyntaxRole.Heading)
                p < end && src[p] == '>' -> sink.add(p, end, SyntaxRole.Comment)
                else -> {
                    if (p + 1 < end && (src[p] == '-' || src[p] == '*' || src[p] == '+') && src[p + 1] == ' ') {
                        sink.add(p, p + 1, SyntaxRole.Keyword)
                    }
                    markdownInline(p, end)
                }
            }
            lineStart = end + 1
        }
    }

    private fun markdownInline(from: Int, end: Int) {
        var i = from
        while (i < end) {
            val c = src[i]
            if (c == '`') {
                val close = src.indexOf('`', i + 1)
                val e = if (close < 0 || close >= end) end else close + 1
                sink.add(i, e, SyntaxRole.String)
                i = e
                continue
            }
            if (c == ']' && i + 1 < end && src[i + 1] == '(') {
                val close = src.indexOf(')', i + 2)
                val e = if (close < 0 || close >= end) end else close + 1
                sink.add(i + 1, e, SyntaxRole.Link)
                i = e
                continue
            }
            i++
        }
    }
}
