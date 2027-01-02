package dev.usetroupe.android.feature.chat.transcript.markdown

/**
 * Options for a parse. [filePathLinks] turns bare local paths and links to local paths into
 * [MdFilePath] (the PWA does this only when the chat has a working directory,
 * `chat-agent-prose.tsx:361-371`). [math] reads formulas ([mathAt]), as the text of a card does and
 * a reply does not. A formula can take in blocks that came before it closed, so only for
 * [parseMarkdown], not for a [MarkdownStreamParser] that keeps its settled blocks.
 */
data class MarkdownOptions(val filePathLinks: Boolean = true, val math: Boolean = false)

/**
 * Parses a whole document. With [streaming] true, the tail block is completed the way Streamdown's
 * `parseIncompleteMarkdown` does (open `**`, backticks and links are closed; an unfinished link
 * gets [MdLink.incomplete]).
 */
fun parseMarkdown(source: String, streaming: Boolean = false, options: MarkdownOptions = MarkdownOptions()): List<MdBlock> =
    MarkdownStreamParser(options).update(source, streaming)

/**
 * Append-only incremental parser for a streaming reply. When the new source extends the previous
 * one, the text is parsed again only from the start of the previous second-to-last top-level
 * block (a new last line can still turn the line before it into a table delimiter row or a lazy
 * continuation), moved further back over any list (a list can absorb items after blank lines) and
 * any image-only paragraph (a gallery run can grow). Every block before that point is reused as the
 * same instance. Any other change parses from scratch.
 *
 * Invariant (tested): `update(s)` equals `parseMarkdown(s, streaming)` for every prefix sequence.
 */
class MarkdownStreamParser(private val options: MarkdownOptions = MarkdownOptions()) {
    private class Raw(val block: MdBlock, val offset: Int)

    /** One output block and the raw top-level blocks `[rawStart, rawEnd)` it came from. */
    private class Entry(val block: MdBlock, val rawStart: Int, val rawEnd: Int)

    private val converter = Converter(options)
    private var source: String? = null
    private var streaming = false
    private var raw: List<Raw> = emptyList()
    private var entries: List<Entry> = emptyList()
    private var output: List<MdBlock> = emptyList()

    fun update(source: String, streaming: Boolean): List<MdBlock> {
        val previous = this.source
        if (previous != null && source == previous && streaming == this.streaming) return output

        var keep = 0
        if (previous != null && source.startsWith(previous) && raw.size >= 2) {
            keep = raw.size - 2
            while (keep > 0 && reparseWithNext(raw[keep - 1].block)) keep--
        }
        val from = if (keep < raw.size && keep > 0) raw[keep].offset else 0
        if (from == 0) keep = 0

        val tail = parseRaw(source, from, streaming)
        val keptEntries = entries.filter { it.rawEnd <= keep }
        val newEntries = ArrayList<Entry>(keptEntries.size + tail.size)
        newEntries.addAll(keptEntries)
        newEntries.addAll(group(tail, keep))

        val newRaw = ArrayList<Raw>(keep + tail.size)
        newRaw.addAll(raw.subList(0, keep))
        newRaw.addAll(tail)

        this.source = source
        this.streaming = streaming
        raw = newRaw
        entries = newEntries
        output = newEntries.map { it.block }
        return output
    }

    private fun reparseWithNext(block: MdBlock): Boolean = block is MdList || imageOnlyItems(block) != null

    private fun parseRaw(source: String, from: Int, streaming: Boolean): List<Raw> {
        val (lines, starts) = splitLines(source.substring(from))
        val located = BlockParser(lines, options.math).parseAll()
        return located.mapIndexed { index, loc ->
            Raw(converter.block(loc.block, streaming && index == located.size - 1), from + starts[loc.startLine])
        }
    }

    /** [mergeGalleries] over raw blocks, remembering which raw blocks each output block covers. */
    private fun group(tail: List<Raw>, base: Int): List<Entry> {
        val out = ArrayList<Entry>()
        var i = 0
        while (i < tail.size) {
            if (imageOnlyItems(tail[i].block) == null) {
                out.add(Entry(tail[i].block, base + i, base + i + 1))
                i++
                continue
            }
            var j = i
            val items = ArrayList<MdImage>()
            while (j < tail.size) {
                val run = imageOnlyItems(tail[j].block) ?: break
                items.addAll(run)
                j++
            }
            if (items.size >= 2) {
                out.add(Entry(MdGallery(items), base + i, base + j))
            } else {
                for (x in i until j) out.add(Entry(tail[x].block, base + x, base + x + 1))
            }
            i = j
        }
        return out
    }
}

/** Plain text of inline nodes, as a reader would copy it. */
fun List<MdInline>.plainText(): String {
    val sb = StringBuilder()
    appendPlain(this, sb)
    return sb.toString()
}

private fun appendPlain(nodes: List<MdInline>, sb: StringBuilder) {
    for (n in nodes) {
        when (n) {
            is MdText -> sb.append(n.text)
            is MdStrong -> appendPlain(n.children, sb)
            is MdEmphasis -> appendPlain(n.children, sb)
            is MdStrike -> appendPlain(n.children, sb)
            is MdCode -> sb.append(n.code)
            is MdMath -> sb.append(n.tex)
            is MdLink -> appendPlain(n.children, sb)
            is MdUrlChip -> sb.append(n.url)
            is MdFilePath -> sb.append(n.label)
            is MdImage -> sb.append(n.alt)
            is MdHardBreak -> sb.append('\n')
        }
    }
}

/** Table export for the table toolbar's Copy (Markdown, CSV, TSV) and Download (CSV, Markdown). */
object TableExport {
    fun markdown(table: MdTable): String {
        val lines = ArrayList<String>()
        lines.add(markdownRow(table.headerText))
        val delimiters = table.headerText.indices.map { index ->
            when (table.alignments.getOrNull(index) ?: MdAlign.Start) {
                MdAlign.Start -> "---"
                MdAlign.Center -> ":---:"
                MdAlign.End -> "---:"
            }
        }
        lines.add("| " + delimiters.joinToString(" | ") + " |")
        for (row in table.rowText) lines.add(markdownRow(row))
        return lines.joinToString("\n")
    }

    fun csv(table: MdTable): String =
        (listOf(table.headerText) + table.rowText).joinToString("\n") { row -> row.joinToString(",") { csvCell(it) } }

    fun tsv(table: MdTable): String =
        (listOf(table.headerText) + table.rowText).joinToString("\n") { row -> row.joinToString("\t") { tsvCell(it) } }

    private fun markdownRow(cells: List<String>): String =
        "| " + cells.joinToString(" | ") { it.replace("|", "\\|").replace('\n', ' ') } + " |"

    private fun csvCell(cell: String): String =
        if (cell.any { it == ',' || it == '"' || it == '\n' || it == '\r' }) "\"" + cell.replace("\"", "\"\"") + "\"" else cell

    private fun tsvCell(cell: String): String = cell.replace('\t', ' ').replace('\n', ' ').replace('\r', ' ')
}
