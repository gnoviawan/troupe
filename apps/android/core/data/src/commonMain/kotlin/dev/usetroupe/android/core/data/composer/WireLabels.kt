package dev.usetroupe.android.core.data.composer

/*
 * The inline labels and context blocks of the chats, notes and canvas layers a prompt mentions
 * (`lib/conversation-envelope.ts`, `lib/composer/note-tokens.ts`, `lib/canvas-mention.ts`).
 */

/** How one kind of mention reads on the wire: `(<kind>: <label>[<gap>] [<idTag><id>])`. */
internal class WireLabel(
    private val kind: String,
    idTag: String,
    /** What the sender adds after the label when it could not read the thing. */
    private val gaps: List<String>,
    private val isIdChar: (Char) -> Boolean,
    private val token: (label: String, id: String) -> PromptToken?,
) {
    private val open = "($kind: "
    private val tail = " [$idTag"
    private val escapedOpening = Regex("\\($kind\\\\(\\\\*): ")

    /** Each well-formed label in [text] as its pill. The id ties a label to one thing, so typed text never matches. */
    fun restore(text: String): String {
        if (tail !in text) return text
        val out = StringBuilder(text.length)
        var i = 0
        while (true) {
            val start = text.indexOf(open, i)
            if (start < 0) break
            out.append(text, i, start)
            val pill = pillAt(text, start)
            out.append(pill?.first ?: "(")
            i = pill?.second ?: (start + 1)
        }
        return out.append(text, i, text.length).toString()
    }

    /**
     * The label that starts at [start], as its pill and the index after it. It is one line and stops
     * at a later opening, so a typed `(note: ` does not swallow the real label after it.
     */
    private fun pillAt(text: String, start: Int): Pair<String, Int>? {
        val from = start + open.length
        var at = from
        while (at < text.length && text[at] != '\n' && !text.startsWith(open, at)) {
            at += 1
            val gap = gaps.firstOrNull { text.startsWith(it + tail, at) }.orEmpty()
            if (!text.startsWith(tail, at + gap.length)) continue
            val id = at + gap.length + tail.length
            var end = id
            while (end < text.length && isIdChar(text[end])) end += 1
            if (end == id || !text.startsWith("])", end)) continue
            val pill = token(unescape(text.substring(from, at)), text.substring(id, end)) ?: continue
            return pill.raw to end + 2
        }
        return null
    }

    /** The inverse of `escapeLabel`: one backslash less before an opening the label itself holds. */
    private fun unescape(label: String): String = escapedOpening.replace(label) { "($kind${it.groupValues[1]}: " }
}

internal val WIRE_LABELS = listOf(
    WireLabel(
        kind = "conversation",
        idTag = "termul-chat:",
        gaps = listOf(
            ", transcript unavailable",
            ", transcript omitted: context limit",
            ", transcript partial: earlier history unavailable",
        ),
        isIdChar = { it != ']' && !it.isJsWhitespace() },
        token = PromptToken::Conversation,
    ),
    WireLabel(
        kind = "canvas",
        idTag = "troupe-canvas:",
        gaps = listOf(
            ", details unavailable: the canvas is not open",
            ", details unavailable: layer not found",
            ", details omitted: context limit",
        ),
        isIdChar = { it in '0'..'9' || it == ',' },
        token = { label, ids -> decodeCanvas("$label$UNIT_SEP$ids") },
    ),
    WireLabel(
        kind = "note",
        idTag = "troupe-note:",
        gaps = emptyList(),
        isIdChar = ::isNoteIdChar,
        token = { label, id -> decodeNote("$label$UNIT_SEP$id") },
    ),
)

/** The block that hands the agent a mentioned chat, note or canvas layer. The user did not write it. */
internal fun isMentionEnvelope(text: String): Boolean =
    isEnvelope(text, "termul-conversation", "id", "title") { id, title -> id.isNotEmpty() && title.isNotEmpty() } ||
        isEnvelope(text, "troupe-note", "id", "label") { id, _ -> isNoteId(id) } ||
        isEnvelope(text, "troupe-canvas", "ids", "label") { ids, _ -> canvasIds(ids) != null }

/** `<tag idName="…" labelName="…">`, a line break, the body, a line break and the closing tag. */
private inline fun isEnvelope(text: String, tag: String, idName: String, labelName: String, valid: (id: String, label: String) -> Boolean): Boolean {
    val idOpen = "<$tag $idName=\""
    if (!text.startsWith(idOpen) || !text.endsWith("\n</$tag>")) return false
    val idEnd = text.indexOf('"', idOpen.length)
    val labelOpen = "\" $labelName=\""
    if (idEnd < 0 || !text.startsWith(labelOpen, idEnd)) return false
    val labelEnd = text.indexOf('"', idEnd + labelOpen.length)
    if (labelEnd < 0 || !text.startsWith("\">\n", labelEnd)) return false
    return valid(text.substring(idOpen.length, idEnd), text.substring(idEnd + labelOpen.length, labelEnd))
}
