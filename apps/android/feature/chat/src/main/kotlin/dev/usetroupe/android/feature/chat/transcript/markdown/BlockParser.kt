package dev.usetroupe.android.feature.chat.transcript.markdown

/*
 * Block structure of a reply, before inline parsing. The rules are a small GFM subset chosen so
 * that appending text can only change the last one or two top-level blocks (see
 * MarkdownStreamParser): no setext headings, no indented code, no reference definitions.
 */

internal sealed interface PBlock

internal class PPara(val lines: List<String>) : PBlock

internal class PHeading(val level: Int, val text: String) : PBlock

internal class PCode(val language: String?, val code: String, val closed: Boolean, val title: String? = null) : PBlock

internal object PHr : PBlock

internal class PQuote(val children: List<PBlock>) : PBlock

internal class PList(val ordered: Boolean, val start: Int, val items: List<PItem>) : PBlock

internal class PItem(val task: Boolean?, val children: List<PBlock>)

internal class PTable(val aligns: List<MdAlign>, val header: List<String>, val rows: List<List<String>>) : PBlock

/** A top-level block and the index of the line it starts on. */
internal class Located(val block: PBlock, val startLine: Int)

internal class Fence(val indent: Int, val char: Char, val length: Int, val info: String)

internal class ListMarker(
    val ordered: Boolean,
    /** `-`, `+` or `*` for a bullet; `.` or `)` for an ordered item. */
    val delimiter: Char,
    val number: Int,
    val contentIndent: Int,
    val content: String,
)

/** Splits [text] into lines with their start offsets; `\r` is dropped and leading tabs expand to 4 columns. */
internal fun splitLines(text: String): Pair<List<String>, IntArray> {
    val lines = ArrayList<String>()
    val starts = ArrayList<Int>()
    var start = 0
    while (true) {
        val nl = text.indexOf('\n', start)
        val end = if (nl < 0) text.length else nl
        var line = text.substring(start, end)
        if (line.endsWith("\r")) line = line.substring(0, line.length - 1)
        lines.add(expandLeadingTabs(line))
        starts.add(start)
        if (nl < 0) break
        start = nl + 1
    }
    return Pair(lines, starts.toIntArray())
}

private fun expandLeadingTabs(line: String): String {
    if (!line.startsWith("\t") && !line.startsWith(" \t") && !line.startsWith("  \t") && !line.startsWith("   \t")) {
        return line
    }
    val sb = StringBuilder()
    var i = 0
    var column = 0
    while (i < line.length && (line[i] == ' ' || line[i] == '\t')) {
        if (line[i] == '\t') {
            val add = 4 - (column % 4)
            repeat(add) { sb.append(' ') }
            column += add
        } else {
            sb.append(' ')
            column++
        }
        i++
    }
    sb.append(line, i, line.length)
    return sb.toString()
}

internal fun indentOf(line: String): Int {
    var i = 0
    while (i < line.length && line[i] == ' ') i++
    return i
}

internal fun fenceOpen(line: String): Fence? {
    val ind = indentOf(line)
    if (ind > 3 || ind >= line.length) return null
    val c = line[ind]
    if (c != '`' && c != '~') return null
    var j = ind
    while (j < line.length && line[j] == c) j++
    val length = j - ind
    if (length < 3) return null
    val info = line.substring(j).trim()
    if (c == '`' && info.contains('`')) return null
    return Fence(ind, c, length, info)
}

internal fun isFenceClose(line: String, fence: Fence): Boolean {
    val ind = indentOf(line)
    if (ind > 3) return false
    var j = ind
    while (j < line.length && line[j] == fence.char) j++
    if (j - ind < fence.length) return false
    return line.substring(j).isBlank()
}

/** `#`..`######` heading: (level, text without the closing sequence). */
internal fun atxHeading(line: String): Pair<Int, String>? {
    val ind = indentOf(line)
    if (ind > 3) return null
    var j = ind
    while (j < line.length && line[j] == '#') j++
    val level = j - ind
    if (level < 1 || level > 6) return null
    if (j < line.length && line[j] != ' ') return null
    var text = line.substring(j).trim()
    var k = text.length
    while (k > 0 && text[k - 1] == '#') k--
    if (k == 0) {
        text = ""
    } else if (k < text.length && text[k - 1] == ' ') {
        text = text.substring(0, k).trim()
    }
    return Pair(level, text)
}

internal fun isThematicBreak(line: String): Boolean {
    if (indentOf(line) > 3) return false
    val t = line.trim()
    if (t.isEmpty()) return false
    val c = t[0]
    if (c != '-' && c != '*' && c != '_') return false
    var count = 0
    for (ch in t) {
        if (ch == c) count++ else if (ch != ' ') return false
    }
    return count >= 3
}

/** The text after a `>` marker (and one optional space), or null. */
internal fun quoteContent(line: String): String? {
    val ind = indentOf(line)
    if (ind > 3 || ind >= line.length || line[ind] != '>') return null
    var j = ind + 1
    if (j < line.length && line[j] == ' ') j++
    return line.substring(j)
}

/**
 * A list item marker. A marker with neither content nor a following space (`-`, `1.`) is not one,
 * so a reply that is still streaming `---` or `**bold**` does not flash an empty list.
 */
internal fun listMarker(line: String): ListMarker? {
    val ind = indentOf(line)
    if (ind > 3 || ind >= line.length) return null
    var j = ind
    val c = line[j]
    val ordered: Boolean
    val delimiter: Char
    var number = 1
    if (c == '-' || c == '+' || c == '*') {
        ordered = false
        delimiter = c
        j++
    } else if (c in '0'..'9') {
        val digitsStart = j
        while (j < line.length && line[j] in '0'..'9' && j - digitsStart < 9) j++
        if (j >= line.length) return null
        if (line[j] != '.' && line[j] != ')') return null
        number = line.substring(digitsStart, j).toInt()
        delimiter = line[j]
        ordered = true
        j++
    } else {
        return null
    }
    if (j >= line.length) return null
    if (line[j] != ' ') return null
    val markerEnd = j
    var k = j
    while (k < line.length && line[k] == ' ') k++
    val spaces = k - markerEnd
    val content: String
    val contentIndent: Int
    if (k >= line.length) {
        content = ""
        contentIndent = markerEnd + 1
    } else if (spaces > 4) {
        content = line.substring(markerEnd + 1)
        contentIndent = markerEnd + 1
    } else {
        content = line.substring(k)
        contentIndent = k
    }
    return ListMarker(ordered, delimiter, number, contentIndent, content)
}

/** Table cells of a row: outer pipes dropped, `\|` unescaped, each cell trimmed. */
internal fun splitCells(line: String): List<String> {
    var s = line.trim()
    if (s.startsWith("|")) s = s.substring(1)
    if (s.endsWith("|") && !s.endsWith("\\|")) s = s.substring(0, s.length - 1)
    val cells = ArrayList<String>()
    val sb = StringBuilder()
    var i = 0
    while (i < s.length) {
        val ch = s[i]
        if (ch == '\\' && i + 1 < s.length && s[i + 1] == '|') {
            sb.append('|')
            i += 2
            continue
        }
        if (ch == '|') {
            cells.add(sb.toString().trim())
            sb.setLength(0)
            i++
            continue
        }
        sb.append(ch)
        i++
    }
    cells.add(sb.toString().trim())
    return cells
}

internal fun delimiterAligns(line: String): List<MdAlign>? {
    if (!line.contains('-') || !line.contains('|')) return null
    val out = ArrayList<MdAlign>()
    for (cell in splitCells(line)) {
        if (cell.isEmpty()) return null
        val left = cell.startsWith(":")
        val right = cell.endsWith(":")
        val core = cell.removePrefix(":").removeSuffix(":")
        if (core.isEmpty() || core.any { it != '-' }) return null
        out.add(
            when {
                left && right -> MdAlign.Center
                right -> MdAlign.End
                else -> MdAlign.Start
            },
        )
    }
    return out
}

/** The column alignments when [lines] at [index] starts a table (header row + delimiter row). */
internal fun tableStart(lines: List<String>, index: Int): List<MdAlign>? {
    if (index + 1 >= lines.size) return null
    val header = lines[index]
    if (!header.contains('|') || indentOf(header) > 3) return null
    val aligns = delimiterAligns(lines[index + 1]) ?: return null
    if (splitCells(header).size != aligns.size) return null
    return aligns
}

/** True for a line that ends a paragraph without a blank line before it. */
internal fun interruptsParagraph(line: String): Boolean {
    if (fenceOpen(line) != null) return true
    if (atxHeading(line) != null) return true
    if (isThematicBreak(line)) return true
    if (quoteContent(line) != null) return true
    val marker = listMarker(line) ?: return false
    if (marker.content.isBlank()) return false
    return !marker.ordered || marker.number == 1
}

/** True when the line [prev] can take a lazy continuation line (it is paragraph text). */
private fun paragraphOpen(prev: String): Boolean =
    !prev.isBlank() && atxHeading(prev) == null && !isThematicBreak(prev) && fenceOpen(prev) == null

internal class BlockParser(private val lines: List<String>, private val math: Boolean = false) {
    private var i = 0

    fun parseAll(): List<Located> {
        val out = ArrayList<Located>()
        while (i < lines.size) {
            if (lines[i].isBlank()) {
                i++
                continue
            }
            val start = i
            out.add(Located(parseBlock(), start))
        }
        return out
    }

    private fun parseBlock(): PBlock {
        val line = lines[i]
        val fence = fenceOpen(line)
        if (fence != null) return parseFence(fence)
        mathAhead()?.let { count ->
            i += count
            return PPara(lines.subList(i - count, i).toList())
        }
        val heading = atxHeading(line)
        if (heading != null) {
            i++
            return PHeading(heading.first, heading.second)
        }
        if (isThematicBreak(line)) {
            i++
            return PHr
        }
        if (quoteContent(line) != null) return parseQuote()
        val marker = listMarker(line)
        if (marker != null) return parseList(marker)
        val aligns = tableStart(lines, i)
        if (aligns != null) return parseTable(aligns)
        return parseParagraph()
    }

    private fun mathAhead(): Int? = if (math) mathLines(lines, i) else null

    private fun parseFence(fence: Fence): PCode {
        i++
        val code = ArrayList<String>()
        var closed = false
        while (i < lines.size) {
            val l = lines[i]
            if (isFenceClose(l, fence)) {
                closed = true
                i++
                break
            }
            code.add(stripIndent(l, fence.indent))
            i++
        }
        if (!closed && code.isNotEmpty() && code[code.size - 1].isEmpty()) code.removeAt(code.size - 1)
        val info = FenceInfo.parse(fence.info)
        return PCode(info.language, code.joinToString("\n"), closed, info.title)
    }

    private fun stripIndent(line: String, indent: Int): String {
        var k = 0
        while (k < indent && k < line.length && line[k] == ' ') k++
        return line.substring(k)
    }

    private fun parseQuote(): PQuote {
        val inner = ArrayList<String>()
        var fence: Fence? = null
        while (i < lines.size) {
            val l = lines[i]
            val content = quoteContent(l)
            if (content != null) {
                inner.add(content)
                fence = trackFence(fence, content)
                i++
                continue
            }
            if (l.isBlank()) break
            val prev = if (inner.isEmpty()) "" else inner[inner.size - 1]
            if (fence == null && paragraphOpen(prev) && !interruptsParagraph(l)) {
                inner.add(l.trimStart())
                i++
                continue
            }
            break
        }
        return PQuote(BlockParser(inner, math).parseAll().map { it.block })
    }

    private fun trackFence(open: Fence?, line: String): Fence? {
        if (open == null) return fenceOpen(line)
        return if (isFenceClose(line, open)) null else open
    }

    private fun parseList(first: ListMarker): PList {
        val items = ArrayList<PItem>()
        var marker: ListMarker? = first
        while (marker != null) {
            val current: ListMarker = marker
            i++
            val content = ArrayList<String>()
            content.add(current.content)
            var fence: Fence? = fenceOpen(current.content)
            while (i < lines.size) {
                val l = lines[i]
                if (l.isBlank()) {
                    content.add("")
                    i++
                    continue
                }
                if (indentOf(l) >= current.contentIndent) {
                    val d = l.substring(current.contentIndent)
                    content.add(d)
                    fence = trackFence(fence, d)
                    i++
                    continue
                }
                if (fence != null) break
                if (listMarker(l) != null) break
                val prev = content[content.size - 1]
                if (paragraphOpen(prev) && !interruptsParagraph(l) && quoteContent(prev) == null) {
                    content.add(l.trimStart())
                    i++
                    continue
                }
                break
            }
            // Trailing blank lines belong to whatever follows the item.
            while (content.size > 1 && content[content.size - 1].isBlank()) {
                content.removeAt(content.size - 1)
                i--
            }
            var task: Boolean? = null
            val head = content[0]
            if (head.length >= 3 && head[0] == '[' && head[2] == ']' && (head.length == 3 || head[3] == ' ')) {
                val mark = head[1]
                if (mark == ' ' || mark == 'x' || mark == 'X') {
                    task = mark != ' '
                    content[0] = if (head.length > 3) head.substring(4) else ""
                }
            }
            items.add(PItem(task, BlockParser(content, math).parseAll().map { it.block }))

            marker = null
            var j = i
            while (j < lines.size && lines[j].isBlank()) j++
            if (j < lines.size && !isThematicBreak(lines[j])) {
                val next = listMarker(lines[j])
                if (next != null && next.ordered == first.ordered && next.delimiter == first.delimiter) {
                    i = j
                    marker = next
                }
            }
        }
        return PList(first.ordered, if (first.ordered) first.number else 1, items)
    }

    private fun parseTable(aligns: List<MdAlign>): PTable {
        val width = aligns.size
        val header = splitCells(lines[i])
        i += 2
        val rows = ArrayList<List<String>>()
        while (i < lines.size) {
            val l = lines[i]
            if (l.isBlank() || !l.contains('|')) break
            val cells = splitCells(l)
            val row = ArrayList<String>(width)
            for (c in 0 until width) row.add(if (c < cells.size) cells[c] else "")
            rows.add(row)
            i++
        }
        return PTable(aligns, header, rows)
    }

    private fun parseParagraph(): PPara {
        val para = ArrayList<String>()
        para.add(lines[i])
        i++
        while (i < lines.size) {
            val l = lines[i]
            if (l.isBlank() || interruptsParagraph(l) || tableStart(lines, i) != null || mathAhead() != null) break
            para.add(l)
            i++
        }
        return PPara(para)
    }
}

/**
 * A fence's info string: the language, and the file it shows when the info names one
 * (```` ```css login.css ````, ```` ```ts title="src/a.ts" ````, ```` ```ts:src/a.ts ```` or
 * ```` ```login.css ````). The title is the base name; a bare file name also gives the language.
 */
internal data class FenceInfo(val language: String?, val title: String?) {
    companion object {
        private val FILE = Regex("""^[\w@.~/\\-]*[\w-]\.[A-Za-z0-9]{1,10}$""")
        private val TITLE_ATTR = Regex("""(?:title|filename|file)\s*=\s*["']?([^"'\s]+)["']?""", RegexOption.IGNORE_CASE)

        fun parse(info: String): FenceInfo {
            val words = info.trim().split(' ', '\t').filter { it.isNotEmpty() }
            val first = words.firstOrNull() ?: return FenceInfo(null, null)
            if (TITLE_ATTR.find(first)?.range?.first == 0) return FenceInfo(null, TITLE_ATTR.find(info)?.groupValues?.get(1)?.let(::baseName))
            val (lang, inlinePath) = if (':' in first) first.substringBefore(':') to first.substringAfter(':') else first to null
            val attr = TITLE_ATTR.find(info)?.groupValues?.get(1)
            val path = attr ?: inlinePath?.takeIf { FILE.matches(it) } ?: words.getOrNull(1)?.takeIf { FILE.matches(it) }
            if (path == null && FILE.matches(lang) && lang.contains('.')) {
                return FenceInfo(lang.substringAfterLast('.').lowercase(), baseName(lang))
            }
            return FenceInfo(lang.lowercase().ifEmpty { null }, path?.let(::baseName))
        }

        private fun baseName(path: String): String = path.substringAfterLast('/').substringAfterLast('\\')
    }
}
