package dev.usetroupe.android.feature.chat.transcript.markdown

/**
 * A reply as a reader would copy it off the screen: the text without markdown syntax. Code keeps
 * its lines, list items keep a bullet or number, a table becomes tab-separated rows, a rule is
 * dropped. "Copy as Markdown" copies the source instead.
 */
fun markdownPlainText(source: String): String =
    blocksPlain(parseMarkdown(source)).trim()

private fun blocksPlain(blocks: List<MdBlock>): String =
    blocks.mapNotNull(::blockPlain).filter { it.isNotEmpty() }.joinToString("\n\n")

private fun blockPlain(block: MdBlock): String? = when (block) {
    is MdParagraph -> block.inlines.plainText()
    is MdHeading -> block.inlines.plainText()
    is MdCodeBlock -> block.code.trimEnd('\n')
    is MdBlockquote -> blocksPlain(block.blocks)
    is MdTable -> TableExport.tsv(block)
    is MdGallery -> block.images.joinToString("\n") { it.alt.ifBlank { it.url } }
    is MdList -> block.items.mapIndexed { index, item ->
        val marker = when {
            item.task == true -> "☑ "
            item.task == false -> "☐ "
            block.ordered -> "${block.start + index}. "
            else -> "• "
        }
        val body = item.blocks.mapNotNull(::blockPlain).filter { it.isNotEmpty() }.joinToString("\n")
        marker + body.replace("\n", "\n" + " ".repeat(marker.length))
    }.joinToString("\n")
    MdThematicBreak -> null
}
