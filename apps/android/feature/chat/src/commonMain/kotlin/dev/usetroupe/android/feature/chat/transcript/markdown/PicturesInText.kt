package dev.usetroupe.android.feature.chat.transcript.markdown

import dev.usetroupe.android.feature.chat.transcript.media.linkedMediaKind

/** One piece of a paragraph or heading that has pictures in it. */
internal sealed interface TextPart {
    data class Words(val inlines: List<MdInline>) : TextPart

    data class Pictures(val images: List<MdImage>) : TextPart
}

/**
 * [inlines] cut at its pictures, which stand between the words as blocks of their own: a line of
 * text on a phone has no room for one. Null when there is none.
 */
internal fun partsAtPictures(inlines: List<MdInline>): List<TextPart>? {
    if (inlines.none { it is MdImage }) return null
    val parts = ArrayList<TextPart>()
    val words = ArrayList<MdInline>()
    val images = ArrayList<MdImage>()
    fun endWords() {
        val kept = trimmed(words)
        if (kept.isEmpty()) return
        if (images.isNotEmpty()) parts += TextPart.Pictures(images.toList())
        images.clear()
        parts += TextPart.Words(kept)
        words.clear()
    }
    for (node in inlines) {
        if (node is MdImage) {
            endWords()
            words.clear()
            images += node
        } else {
            words += node
        }
    }
    endWords()
    if (images.isNotEmpty()) parts += TextPart.Pictures(images.toList())
    return parts
}

/** What joins two pictures or ends a sentence with one, and says nothing on a line of its own. */
private const val JOINTS = ".,;:!?)(|/→-–—"

/** [words] without the space around them; none when only a full stop or an arrow stood beside the picture. */
internal fun trimmed(words: List<MdInline>): List<MdInline> {
    if (words.all { it is MdText && it.text.all { c -> c.isWhitespace() || c in JOINTS } || it == MdHardBreak }) return emptyList()
    val blank = { node: MdInline -> node == MdHardBreak || node is MdText && node.text.isBlank() }
    val kept = words.dropWhile(blank).dropLastWhile(blank).toMutableList()
    (kept.firstOrNull() as? MdText)?.let { kept[0] = MdText(it.text.trimStart()) }
    (kept.lastOrNull() as? MdText)?.let { kept[kept.lastIndex] = MdText(it.text.trimEnd()) }
    return kept
}

/**
 * The pictures and videos that show under a paragraph or heading, each once (`mediaLinkPreview`,
 * `chat-markdown-images.ts`): those a link leads to, whose words stay in the sentence, and those
 * inside bold text or a link, whose alt text does.
 */
internal fun picturesUnder(inlines: List<MdInline>): List<MdImage> {
    val out = LinkedHashMap<String, MdImage>()
    fun walk(nodes: List<MdInline>, top: Boolean) {
        for (node in nodes) {
            when (node) {
                is MdImage -> if (!top && node.url.isNotBlank()) out.getOrPut(node.url) { node }
                is MdFilePath -> if (node.linked && linkedMediaKind(node.path) != null) {
                    // The path is decoded already, so its percent signs are its own.
                    out.getOrPut(node.path) { MdImage(node.label, node.path.replace("%", "%25")) }
                }
                is MdStrong -> walk(node.children, top = false)
                is MdEmphasis -> walk(node.children, top = false)
                is MdStrike -> walk(node.children, top = false)
                is MdLink -> walk(node.children, top = false)
                is MdText, is MdCode, is MdMath, is MdUrlChip, MdHardBreak -> Unit
            }
        }
    }
    walk(inlines, top = true)
    return out.values.toList()
}

/** Every picture of a table's cell. */
internal fun cellPictures(cell: List<MdInline>): List<MdImage> =
    cell.filterIsInstance<MdImage>().filter { it.url.isNotBlank() } + picturesUnder(cell)
