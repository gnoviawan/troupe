package dev.usetroupe.android.feature.chat.transcript.markdown

/**
 * Inline markdown: code spans, emphasis, strikethrough, links, images, autolinks, bare URLs and
 * file paths. A simplified CommonMark: emphasis closers are found by scanning (skipping code spans
 * and links) rather than with the full delimiter-run algorithm.
 *
 * `tail` is true for the last leaf of a streaming reply: an opener with no closer then closes at the
 * end, as Streamdown's `parseIncompleteMarkdown` does.
 */
internal class InlineParser(private val options: MarkdownOptions) {

    fun parse(s: String, tail: Boolean): List<MdInline> {
        val out = Out(options.filePathLinks)
        parseRange(s, 0, s.length, tail, inLink = false, out = out)
        return out.finish()
    }

    private fun sub(s: String, from: Int, to: Int, tail: Boolean, inLink: Boolean): List<MdInline> {
        val out = Out(options.filePathLinks && !inLink)
        parseRange(s, from, to, tail, inLink, out)
        return out.finish()
    }

    private fun parseRange(s: String, from: Int, to: Int, tail: Boolean, inLink: Boolean, out: Out) {
        var i = from
        while (i < to) {
            val c = s[i]
            val pathEnd = windowsPathEnd(s, i, to)
            if (pathEnd > i) {
                out.text(s.substring(i, pathEnd))
                i = pathEnd
                continue
            }
            val formula = math(s, i, to)
            i = when {
                formula != null -> {
                    out.node(MdMath(s.substring(formula.from, formula.to), formula.display))
                    formula.end
                }
                c == '\\' -> escape(s, i, to, out)
                c == '\n' -> {
                    out.newline()
                    skipSpaces(s, i + 1, to)
                }
                c == '`' -> codeSpan(s, i, to, tail, out)
                c == '!' && i + 1 < to && s[i + 1] == '[' -> link(s, i, to, tail, inLink, out, image = true)
                c == '[' && !inLink -> link(s, i, to, tail, inLink, out, image = false)
                c == '<' -> autolink(s, i, to, out)
                c == '*' || c == '_' -> emphasis(s, i, to, tail, inLink, out)
                c == '~' -> strike(s, i, to, tail, inLink, out)
                (c == 'h' || c == 'H') && !inLink -> bareUrl(s, i, to, out)
                else -> {
                    out.text(c)
                    i + 1
                }
            }
        }
    }

    private fun math(s: String, i: Int, to: Int): MathAt? = if (options.math) mathAt(s, i, to) else null

    private fun skipSpaces(s: String, start: Int, to: Int): Int {
        var k = start
        while (k < to && (s[k] == ' ' || s[k] == '\t')) k++
        return k
    }

    private fun escape(s: String, i: Int, to: Int, out: Out): Int {
        if (i + 1 >= to) {
            out.text('\\')
            return i + 1
        }
        val n = s[i + 1]
        if (n == '\n') {
            out.hardBreak()
            return skipSpaces(s, i + 2, to)
        }
        if (isAsciiPunctuation(n)) {
            out.text(n)
            return i + 2
        }
        out.text('\\')
        return i + 1
    }

    private fun codeSpan(s: String, i: Int, to: Int, tail: Boolean, out: Out): Int {
        var j = i
        while (j < to && s[j] == '`') j++
        val close = findCodeClose(s, j, to, j - i)
        if (close >= 0) {
            out.node(MdCode(normalizeCode(s.substring(j, close))))
            return close + (j - i)
        }
        if (tail && j < to) {
            out.node(MdCode(normalizeCode(s.substring(j, to))))
            return to
        }
        out.text(s.substring(i, j))
        return j
    }

    private fun normalizeCode(raw: String): String {
        val code = raw.replace('\n', ' ')
        if (code.length >= 2 && code[0] == ' ' && code[code.length - 1] == ' ' && code.isNotBlank()) {
            return code.substring(1, code.length - 1)
        }
        return code
    }

    private fun link(s: String, i: Int, to: Int, tail: Boolean, inLink: Boolean, out: Out, image: Boolean): Int {
        val open = if (image) i + 1 else i
        val prefix = if (image) "![" else "["
        val close = findBracketClose(s, open, to)
        if (close < 0) {
            out.text(prefix)
            return open + 1
        }
        if (close + 1 < to && s[close + 1] == '(') {
            val parenEnd = findParenClose(s, close + 1, to)
            if (parenEnd >= 0) {
                val href = destination(s.substring(close + 2, parenEnd))
                emitLink(s, open + 1, close, href, image, out, incomplete = false)
                return parenEnd + 1
            }
            if (tail) {
                emitLink(s, open + 1, close, "", image, out, incomplete = true)
                return to
            }
        }
        out.text(prefix)
        return open + 1
    }

    private fun emitLink(s: String, labelFrom: Int, labelTo: Int, href: String, image: Boolean, out: Out, incomplete: Boolean) {
        val label = sub(s, labelFrom, labelTo, tail = false, inLink = true)
        if (image) {
            out.node(MdImage(label.plainText(), href))
            return
        }
        if (!incomplete && options.filePathLinks && label.none { it is MdImage }) {
            val local = FilePaths.localLinkPath(href)
            if (local != null) {
                val (path, line) = FilePaths.splitLinkPath(local)
                val text = label.plainText().trim()
                out.node(MdFilePath(path, line, text.ifEmpty { local }, linked = true))
                return
            }
        }
        out.node(MdLink(href, label, incomplete))
    }

    /** A Windows path keeps its backslashes: strict markdown makes `C:\proj_out` of `C:\proj\_out`. */
    private fun destination(inner: String): String = written(inner).let { if (isWindowsPath(it)) it else unescape(it) }

    private fun unescape(value: String): String {
        if (!value.contains('\\')) return value
        val sb = StringBuilder()
        var k = 0
        while (k < value.length) {
            val ch = value[k]
            if (ch == '\\' && k + 1 < value.length && isAsciiPunctuation(value[k + 1])) {
                sb.append(value[k + 1])
                k += 2
            } else {
                sb.append(ch)
                k++
            }
        }
        return sb.toString()
    }

    private fun autolink(s: String, i: Int, to: Int, out: Out): Int {
        var end = i + 1
        while (end < to && s[end] != '>' && s[end] != '<' && !s[end].isWhitespace()) end++
        if (end >= to || s[end] != '>' || end == i + 1) {
            out.text('<')
            return i + 1
        }
        val inner = s.substring(i + 1, end)
        if (SCHEME.containsMatchIn(inner)) {
            if (inner.startsWith("http://", ignoreCase = true) || inner.startsWith("https://", ignoreCase = true)) {
                out.node(MdUrlChip(inner))
            } else {
                out.node(MdLink(inner, listOf(MdText(inner))))
            }
            return end + 1
        }
        if (inner.contains('@') && !inner.contains(':')) {
            out.node(MdLink("mailto:$inner", listOf(MdText(inner))))
            return end + 1
        }
        out.text('<')
        return i + 1
    }

    private fun emphasis(s: String, i: Int, to: Int, tail: Boolean, inLink: Boolean, out: Out): Int {
        val ch = s[i]
        var j = i
        while (j < to && s[j] == ch) j++
        val n = j - i
        val prev = if (i > 0) s[i - 1] else ' '
        val next = if (j < to) s[j] else ' '
        val canOpen = !next.isWhitespace() && (ch == '*' || !prev.isLetterOrDigit())
        if (!canOpen) {
            out.text(s.substring(i, j))
            return j
        }
        if (n >= 3) {
            val close = findCloser(s, j, to, ch, 3)
            if (close >= 0) {
                val inner = sub(s, j, close, tail = false, inLink = inLink)
                out.node(MdStrong(listOf(MdEmphasis(inner))))
                return close + 3
            }
            out.text(s.substring(i, i + n - 2))
            return i + n - 2
        }
        val close = findCloser(s, j, to, ch, n)
        if (close >= 0) {
            val inner = sub(s, j, close, tail = false, inLink = inLink)
            out.node(if (n == 2) MdStrong(inner) else MdEmphasis(inner))
            return close + n
        }
        if (tail && j < to) {
            val inner = sub(s, j, to, tail = true, inLink = inLink)
            out.node(if (n == 2) MdStrong(inner) else MdEmphasis(inner))
            return to
        }
        out.text(s.substring(i, j))
        return j
    }

    /**
     * The index where a closing run for an opener of [len] begins (for a longer run, its last [len]
     * characters), or -1.
     */
    private fun findCloser(s: String, from: Int, to: Int, ch: Char, len: Int): Int {
        var k = from
        while (k < to) {
            val c = s[k]
            val formula = math(s, k, to)
            if (formula != null) {
                k = formula.end
                continue
            }
            if (c == '\\') {
                k += 2
                continue
            }
            if (c == '`') {
                k = skipCode(s, k, to)
                continue
            }
            if (c == '[') {
                k = skipLink(s, k, to)
                continue
            }
            if (c == ch) {
                var e = k
                while (e < to && s[e] == ch) e++
                val run = e - k
                val after = if (e < to) s[e] else ' '
                val rightFlanking = k > from && !s[k - 1].isWhitespace()
                val underscoreOk = ch == '*' || !after.isLetterOrDigit()
                if (rightFlanking && underscoreOk) {
                    if (run == len) return k
                    if (run >= 3 && run > len) return e - len
                }
                k = e
                continue
            }
            k++
        }
        return -1
    }

    private fun strike(s: String, i: Int, to: Int, tail: Boolean, inLink: Boolean, out: Out): Int {
        var j = i
        while (j < to && s[j] == '~') j++
        if (j - i != 2 || j >= to || s[j].isWhitespace()) {
            out.text(s.substring(i, j))
            return j
        }
        var k = j
        while (k < to) {
            val c = s[k]
            if (c == '\\') {
                k += 2
                continue
            }
            if (c == '`') {
                k = skipCode(s, k, to)
                continue
            }
            if (c == '~') {
                var e = k
                while (e < to && s[e] == '~') e++
                if (e - k == 2 && k > j && !s[k - 1].isWhitespace()) {
                    out.node(MdStrike(sub(s, j, k, tail = false, inLink = inLink)))
                    return e
                }
                k = e
                continue
            }
            k++
        }
        if (tail) {
            out.node(MdStrike(sub(s, j, to, tail = true, inLink = inLink)))
            return to
        }
        out.text(s.substring(i, j))
        return j
    }

    private fun bareUrl(s: String, i: Int, to: Int, out: Out): Int {
        val startsUrl = s.startsWith("http://", i, ignoreCase = true) || s.startsWith("https://", i, ignoreCase = true)
        val prevOk = i == 0 || s[i - 1].isWhitespace() || s[i - 1] in "*_~(\"'"
        if (!startsUrl || !prevOk) {
            out.text(s[i])
            return i + 1
        }
        var end = i
        while (end < to && !s[end].isWhitespace() && s[end] != '<') end++
        val url = trimUrl(s.substring(i, end))
        val schemeEnd = url.indexOf("://") + 3
        var hostEnd = schemeEnd
        while (hostEnd < url.length && url[hostEnd] != '/' && url[hostEnd] != '?' && url[hostEnd] != '#' && url[hostEnd] != ':') {
            hostEnd++
        }
        val host = url.substring(minOf(schemeEnd, url.length), hostEnd)
        if (host.isEmpty() || !host.contains('.') || host.startsWith(".") || host.endsWith(".")) {
            out.text(s[i])
            return i + 1
        }
        out.node(MdUrlChip(url))
        return i + url.length
    }

    /** GFM autolink trailing punctuation: `?!.,:*_~'"` and an unbalanced `)` are not part of the URL. */
    private fun trimUrl(raw: String): String {
        var url = raw
        while (url.isNotEmpty()) {
            val last = url[url.length - 1]
            if (last in "?!.,:*_~'\"") {
                url = url.substring(0, url.length - 1)
                continue
            }
            if (last == ')') {
                val opens = url.count { it == '(' }
                val closes = url.count { it == ')' }
                if (closes > opens) {
                    url = url.substring(0, url.length - 1)
                    continue
                }
            }
            break
        }
        return url
    }

    /** Collects plain text and nodes; text is split into file-path links on flush. */
    private class Out(private val filePaths: Boolean) {
        private val nodes = ArrayList<MdInline>()
        private val buf = StringBuilder()

        fun text(c: Char) {
            buf.append(c)
        }

        fun text(s: String) {
            buf.append(s)
        }

        fun node(n: MdInline) {
            flush()
            nodes.add(n)
        }

        fun newline() {
            val spaces = stripTrailingSpaces()
            if (spaces >= 2) node(MdHardBreak) else buf.append(' ')
        }

        fun hardBreak() {
            stripTrailingSpaces()
            node(MdHardBreak)
        }

        private fun stripTrailingSpaces(): Int {
            var k = buf.length
            while (k > 0 && buf[k - 1] == ' ') k--
            val spaces = buf.length - k
            buf.setLength(k)
            return spaces
        }

        private fun flush() {
            if (buf.isEmpty()) return
            val t = buf.toString()
            buf.setLength(0)
            if (!filePaths) {
                nodes.add(MdText(t))
                return
            }
            var cursor = 0
            for (m in FilePaths.find(t)) {
                if (m.start > cursor) nodes.add(MdText(t.substring(cursor, m.start)))
                val (path, line) = FilePaths.splitBare(m.text)
                nodes.add(MdFilePath(path, line, m.text))
                cursor = m.start + m.text.length
            }
            if (cursor < t.length) nodes.add(MdText(t.substring(cursor)))
        }

        fun finish(): List<MdInline> {
            flush()
            val merged = ArrayList<MdInline>(nodes.size)
            for (n in nodes) {
                val last = merged.lastOrNull()
                if (n is MdText && last is MdText) {
                    merged[merged.size - 1] = MdText(last.text + n.text)
                } else {
                    merged.add(n)
                }
            }
            return merged
        }
    }

    companion object {
        /** `"May"`, `'May'`, `(May)`, or a size as some write it after a picture: `=300x200`. */
        private val TITLE = Regex("""\s+(?:"[^"\\]*(?:\\.[^"\\]*)*"|'[^'\\]*(?:\\.[^'\\]*)*'|\([^()]*\)|=\d*x\d*)$""")
        private val SCHEME = Regex("^[a-zA-Z][a-zA-Z0-9+.-]{1,31}:")

        /** `C:\` or `..\`: what follows is a path of Windows, and its backslashes escape nothing. */
        private val WINDOWS_PATH = Regex("""(?:[A-Za-z]:|\.{1,2})\\""")

        /** No letter or digit can be escaped, so in `out\_new\a.png` a backslash ends a folder's name. */
        private val FOLDER_END = Regex("""\\[\p{L}\p{N}]""")

        private fun isWindowsPath(destination: String): Boolean = '\\' in destination &&
            (WINDOWS_PATH.matchesAt(destination, 0) || !isAddress(destination) && FOLDER_END.containsMatchIn(destination))

        private fun isAddress(destination: String): Boolean = SCHEME.containsMatchIn(destination) && !destination.startsWith("file:", ignoreCase = true)

        /**
         * The destination in `(url)` or `(<url>)` as it is written, without the title after it. An agent
         * often writes a file name with spaces as it is, which strict markdown would not take for a link
         * at all; here it is the name. An address has none, so it ends at the first.
         */
        private fun written(inner: String): String {
            val t = inner.trim()
            if (t.startsWith("<")) return t.substring(1).substringBefore('>')
            if (isAddress(t)) return t.takeWhile { !it.isWhitespace() }
            return TITLE.replace(t, "").substringBefore('\n').trimEnd()
        }

        /** The end of the path with a drive that starts at [i] in running text, or [i] when there is none. */
        fun windowsPathEnd(s: String, i: Int, to: Int): Int {
            if (i + 2 >= to || s[i + 1] != ':' || s[i + 2] != '\\' || !(s[i] in 'a'..'z' || s[i] in 'A'..'Z')) return i
            if (i > 0 && s[i - 1].isLetterOrDigit()) return i
            var end = i
            while (end < to && !s[end].isWhitespace() && s[end] !in "*?\"<>|`") end++
            return end
        }

        fun isAsciiPunctuation(c: Char): Boolean = c in "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"

        /** End of the code span starting at [k], or the end of its backtick run when it never closes. */
        fun skipCode(s: String, k: Int, to: Int): Int {
            var j = k
            while (j < to && s[j] == '`') j++
            val close = findCodeClose(s, j, to, j - k)
            return if (close >= 0) close + (j - k) else j
        }

        /** Start of the closing run of exactly [n] backticks at or after [from], or -1. */
        fun findCodeClose(s: String, from: Int, to: Int, n: Int): Int {
            var k = from
            while (k < to) {
                if (s[k] == '`') {
                    var e = k
                    while (e < to && s[e] == '`') e++
                    if (e - k == n) return k
                    k = e
                } else {
                    k++
                }
            }
            return -1
        }

        /** Past a whole `[label](dest)` starting at [k], else just past the `[`. */
        fun skipLink(s: String, k: Int, to: Int): Int {
            val close = findBracketClose(s, k, to)
            if (close >= 0 && close + 1 < to && s[close + 1] == '(') {
                val paren = findParenClose(s, close + 1, to)
                if (paren >= 0) return paren + 1
            }
            return k + 1
        }

        fun findBracketClose(s: String, open: Int, to: Int): Int {
            var depth = 0
            var k = open
            while (k < to) {
                val ch = s[k]
                if (ch == '\\') {
                    k += 2
                    continue
                }
                if (ch == '`') {
                    k = skipCode(s, k, to)
                    continue
                }
                if (ch == '[') {
                    depth++
                } else if (ch == ']') {
                    depth--
                    if (depth == 0) return k
                }
                k++
            }
            return -1
        }

        fun findParenClose(s: String, open: Int, to: Int): Int {
            val plain = parenClose(s, open, to, escapes = false)
            val slash = s.indexOf('\\', open)
            if (slash < 0 || slash >= (if (plain < 0) to else plain)) return plain
            if (plain >= 0 && isWindowsPath(written(s.substring(open + 1, plain)))) return plain
            return parenClose(s, open, to, escapes = true)
        }

        private fun parenClose(s: String, open: Int, to: Int, escapes: Boolean): Int {
            var depth = 0
            var k = open
            while (k < to) {
                val ch = s[k]
                if (ch == '\\' && escapes) {
                    k += 2
                    continue
                }
                if (ch == '(') {
                    depth++
                } else if (ch == ')') {
                    depth--
                    if (depth == 0) return k
                }
                k++
            }
            return -1
        }
    }
}
