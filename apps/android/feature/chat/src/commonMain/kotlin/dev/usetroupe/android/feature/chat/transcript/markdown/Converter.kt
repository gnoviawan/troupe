package dev.usetroupe.android.feature.chat.transcript.markdown

/** Turns parsed block structure into [MdBlock]s, inline-parsing every leaf. */
internal class Converter(private val options: MarkdownOptions) {
    private val inline = InlineParser(options)

    /** [tail]: this block holds the last leaf of a streaming reply. */
    fun block(b: PBlock, tail: Boolean): MdBlock = when (b) {
        is PPara -> MdParagraph(inline.parse(joinParagraph(b.lines), tail))
        is PHeading -> {
            val inlines = inline.parse(b.text, tail)
            MdHeading(b.level, inlines, slug(inlines.plainText()))
        }
        is PCode -> if (options.math && b.closed && b.language in MathLanguages && b.code.isNotBlank()) {
            MdParagraph(listOf(MdMath(b.code, display = true)))
        } else {
            MdCodeBlock(b.language, b.code, b.closed, b.title)
        }
        is PHr -> MdThematicBreak
        is PQuote -> MdBlockquote(blocks(b.children, tail))
        is PList -> MdList(
            ordered = b.ordered,
            start = b.start,
            items = b.items.mapIndexed { index, item ->
                MdListItem(item.task, blocks(item.children, tail && index == b.items.size - 1))
            },
        )
        is PTable -> MdTable(
            alignments = b.aligns,
            header = b.header.map { inline.parse(it, false) },
            rows = b.rows.map { row -> row.map { inline.parse(it, false) } },
            headerText = b.header,
            rowText = b.rows,
        )
    }

    private fun blocks(children: List<PBlock>, tail: Boolean): List<MdBlock> =
        mergeGalleries(children.mapIndexed { index, child -> block(child, tail && index == children.size - 1) })

    private fun joinParagraph(lines: List<String>): String =
        lines.joinToString("\n") { it.trimStart() }.trimEnd()
}

private val MathLanguages = setOf("math", "latex")

/** GitHub-style heading slug: lowercase, spaces to hyphens, other punctuation dropped. */
internal fun slug(text: String): String {
    val sb = StringBuilder()
    for (c in text.trim().lowercase()) {
        if (c.isLetterOrDigit() || c == '-' || c == '_') {
            sb.append(c)
        } else if (c == ' ') {
            sb.append('-')
        }
    }
    return sb.toString()
}

private val VIDEO_EXTENSIONS = setOf("mp4", "webm", "mov", "m4v", "ogv", "mkv")

private fun isStillImageUrl(url: String): Boolean {
    val lower = url.trim().lowercase()
    if (lower.startsWith("data:")) return lower.startsWith("data:image/")
    val path = lower.substringBefore('#').substringBefore('?')
    val ext = path.substringAfterLast('.', "")
    return ext !in VIDEO_EXTENSIONS
}

/**
 * The still images of a paragraph that holds only images and whitespace, else null
 * (`imageOnlyParagraph`, `chat-markdown-images.ts`). An image whose destination is still streaming
 * (empty url) counts toward the run but adds no item; a video breaks the run.
 */
internal fun imageOnlyItems(block: MdBlock): List<MdImage>? {
    if (block !is MdParagraph) return null
    val items = ArrayList<MdImage>()
    var sawImage = false
    for (node in block.inlines) {
        when {
            node is MdImage && node.url.isBlank() -> sawImage = true
            node is MdImage && isStillImageUrl(node.url) -> {
                sawImage = true
                items.add(node)
            }
            node is MdHardBreak -> Unit
            node is MdText && node.text.isBlank() -> Unit
            else -> return null
        }
    }
    return if (sawImage) items else null
}

/** A run of image-only paragraphs with two or more images becomes one [MdGallery]. */
internal fun mergeGalleries(blocks: List<MdBlock>): List<MdBlock> {
    if (blocks.none { imageOnlyItems(it) != null }) return blocks
    val out = ArrayList<MdBlock>()
    var i = 0
    while (i < blocks.size) {
        if (imageOnlyItems(blocks[i]) == null) {
            out.add(blocks[i])
            i++
            continue
        }
        var j = i
        val items = ArrayList<MdImage>()
        while (j < blocks.size) {
            val run = imageOnlyItems(blocks[j]) ?: break
            items.addAll(run)
            j++
        }
        if (items.size >= 2) {
            out.add(MdGallery(items))
        } else {
            for (x in i until j) out.add(blocks[x])
        }
        i = j
    }
    return out
}
