package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock

/*
 * The display text of a recorded prompt (`lib/skills-wire-reverse.ts` `wireBlocksToDisplay`).
 *
 * The host stores a prompt sent without `displayContent` as the agent got it: `# Agent Skills`
 * framing, `(name)` file markers, chat, note and canvas labels, a tool's instruction text, quoted
 * selections. This reads that framing back into the pills the sender saw. It parses exactly: text
 * that does not match the framing byte for byte is returned unchanged.
 */

/**
 * A prompt as its bubble shows it. [skillPaths] are the skills its framing named, each with its
 * `SKILL.md` path: the pills do not carry them, and a resend frames its wire with them again.
 */
data class DisplayPrompt(val blocks: List<ContentBlock>, val skillPaths: Map<String, String> = emptyMap()) {
    /** The bubble's text, pills as sentinel tokens. Attachments are not in it ([sentAttachments]). */
    val text: String get() = blocks.promptText()
}

/** The text of a prompt's blocks. The clients split one text over blocks only by stream chunk, so nothing goes between. */
fun List<ContentBlock>.promptText(): String =
    (singleOrNull() as? ContentBlock.Text)?.text ?: filterIsInstance<ContentBlock.Text>().joinToString("") { it.text }

/**
 * `wireBlocksToDisplay`: the envelopes of mentioned chats, notes and canvas layers go, and each text
 * block's framing reads as pills. Other blocks pass through, so nothing an Edit or a Retry needs is
 * lost here. Display text goes through unchanged.
 */
fun wireBlocksToDisplay(blocks: List<ContentBlock>): DisplayPrompt {
    val files = unambiguousFilePaths(blocks)
    val skills = LinkedHashMap<String, String>()
    val shown = blocks.mapNotNull { block ->
        when {
            block !is ContentBlock.Text -> block
            isMentionEnvelope(block.text) -> null
            else -> {
                val display = textToDisplay(block.text, files, skills)
                if (display == block.text) block else block.copy(text = display)
            }
        }
    }
    return DisplayPrompt(shown, skills)
}

private fun textToDisplay(wire: String, files: Map<String, String>, skills: MutableMap<String, String>): String {
    val framed = parseSkillFraming(wire)
    framed?.paths?.forEach { (name, path) -> if (name !in skills) skills[name] = path }
    val quoted = selectionContextsToDisplay(framed?.display ?: wire)
    val labelled = WIRE_LABELS.fold(quoted) { text, label -> outsidePills(text, label::restore) }
    return outsidePills(labelled) { restoreFilePills(restoreToolPills(it), files) }
}

/** [restore] over the text between pills. A pill's label is the user's text, so a marker inside it stays text. */
private inline fun outsidePills(text: String, restore: (String) -> String): String {
    if (text.none(::isPromptSentinel)) return restore(text)
    val out = StringBuilder(text.length)
    var last = 0
    for (pill in ANY_TOKEN.findAll(text)) {
        out.append(restore(text.substring(last, pill.range.first))).append(pill.value)
        last = pill.range.last + 1
    }
    return out.append(restore(text.substring(last))).toString()
}

// ----- Skills -----------------------------------------------------------------------------------

private const val SKILLS_HEADER = "# Agent Skills"
private const val SKILLS_SEPARATOR = "\n\n---\n\n"

private class SkillFraming(val display: String, val paths: Map<String, String>)

/** `[\p{L}\p{N}\p{M}_.-]`: a skill name's characters. A letter past the BMP is a surrogate pair, and any pair passes. */
private fun Char.isSkillNameChar(): Boolean = when (category) {
    CharCategory.UPPERCASE_LETTER, CharCategory.LOWERCASE_LETTER, CharCategory.TITLECASE_LETTER,
    CharCategory.MODIFIER_LETTER, CharCategory.OTHER_LETTER,
    CharCategory.NON_SPACING_MARK, CharCategory.COMBINING_SPACING_MARK, CharCategory.ENCLOSING_MARK,
    CharCategory.DECIMAL_DIGIT_NUMBER, CharCategory.LETTER_NUMBER, CharCategory.OTHER_NUMBER,
    CharCategory.SURROGATE,
    -> true
    else -> this == '_' || this == '.' || this == '-'
}

/** `skillsWireTextToDisplay`: [wire] read as `[/command ]# Agent Skills…`, or null when it is not that. */
private fun parseSkillFraming(wire: String): SkillFraming? {
    if (SKILLS_HEADER !in wire) return null
    val text = wire.replace("\r\n", "\n")
    val command = framedCommand(text)
    val body = if (command == null) text else text.substring(command.length + 2)
    val framing = parseSkillBody(body) ?: return null
    if (command == null) return framing
    return SkillFraming("$CMD_START$command$CMD_END ${framing.display}", framing.paths)
}

/** The command of a `/command ` that stands right before the skills header. */
private fun framedCommand(text: String): String? {
    if (!text.startsWith('/')) return null
    val end = text.indexOfFirst { it.isJsWhitespace() }
    return text.takeIf { end > 1 && it.startsWith(" $SKILLS_HEADER", end) }?.substring(1, end)
}

private fun parseSkillBody(body: String): SkillFraming? {
    if (!body.startsWith("$SKILLS_HEADER\n\n")) return null
    val rest = body.substring(SKILLS_HEADER.length + 2)
    val separator = rest.indexOf(SKILLS_SEPARATOR)
    val header = if (separator < 0) rest else rest.substring(0, separator)
    if ("\n\n" in header) return null
    val paths = LinkedHashMap<String, String>()
    for (line in header.split('\n')) {
        // The first ": " splits, so the drive letter of a Windows path survives.
        val split = line.indexOf(": ")
        if (split <= 0 || split + 2 == line.length) return null
        val name = line.substring(0, split)
        if (!name.all { it.isSkillNameChar() }) return null
        if (name !in paths) paths[name] = line.substring(split + 2)
    }
    if (separator < 0) return SkillFraming(paths.keys.joinToString(" ", transform = ::skillPill), paths)
    return restoreSkillPills(rest.substring(separator + SKILLS_SEPARATOR.length), paths.keys)?.let { SkillFraming(it, paths) }
}

/** `skillToken`, which writes no pad: the pad is the web composer's own caret aid. */
private fun skillPill(name: String): String = "$SKILL_START$name$SKILL_END"

/** The `(name)` markers of framed skills as pills; null when none is there, so the text was no framing. */
private fun restoreSkillPills(text: String, framed: Set<String>): String? {
    var found = false
    val display = replaceParenthesised(text) { open ->
        var close = open + 1
        while (close < text.length && text[close].isSkillNameChar()) close += 1
        val name = text.substring(open + 1, close)
        if (text.getOrNull(close) != ')' || name !in framed) return@replaceParenthesised null
        found = true
        skillPill(name) to close + 1
    }
    return display.takeIf { found }
}

/** [text] with each `(` that [replace] answers for swapped: it gives the new text and the index after the old. */
private inline fun replaceParenthesised(text: String, replace: (open: Int) -> Pair<String, Int>?): String {
    val out = StringBuilder(text.length)
    var i = 0
    while (true) {
        val open = text.indexOf('(', i)
        if (open < 0) break
        out.append(text, i, open)
        val hit = replace(open)
        out.append(hit?.first ?: "(")
        i = hit?.second ?: (open + 1)
    }
    return out.append(text, i, text.length).toString()
}

// ----- Quoted selections ------------------------------------------------------------------------

/** `selectionContextsToDisplay`: the inverse of [serializeSelectionContexts]. */
private fun selectionContextsToDisplay(text: String): String {
    if (CONTEXT_LABEL_SUFFIX !in text) return text
    // Text that only carries the label still had its typed markers escaped.
    return parseQuotedPrompt(text) ?: replaceMarkers(text) { slashes, digits -> unescapedMarker(slashes, digits) }
}

private fun contextLabel(n: Int) = "Context $n$CONTEXT_LABEL_SUFFIX"

/** `promptToDisplay`: quote blocks, then the sentence with each `[Context N]` once and in order; else null. */
private fun parseQuotedPrompt(text: String): String? {
    var prefix = ""
    var rest = text
    if (text.startsWith('/')) {
        val end = text.indexOfFirst { it.isJsWhitespace() }
        if (end > 1 && text.startsWith("\n\n${contextLabel(1)}\n", end)) {
            prefix = "$CMD_START${text.substring(1, end)}$CMD_END "
            rest = text.substring(end + 2)
        }
    }
    val lines = rest.split('\n')
    val contexts = ArrayList<PromptToken.Context>()
    var i = 0
    while (lines.getOrNull(i) == contextLabel(contexts.size + 1)) {
        i += 1
        val from = i
        while (i < lines.size && (lines[i] == ">" || lines[i].startsWith("> "))) i += 1
        if (i == from || lines.getOrNull(i) != "") return null
        contexts += quotedContext(lines.subList(from, i).joinToString("\n") { it.drop(2) })
        i += 1
    }
    if (contexts.isEmpty()) return null
    var next = 0
    var valid = true
    val sentence = replaceMarkers(lines.subList(minOf(i, lines.size), lines.size).joinToString("\n")) { slashes, digits ->
        when {
            slashes > 0 -> unescapedMarker(slashes, digits)
            digits.toIntOrNull() != next + 1 || next == contexts.size -> null.also { valid = false }
            else -> contexts[next++].raw
        }
    }
    return if (valid && next == contexts.size) prefix + sentence else null
}

private val FENCE_OPEN = Regex("(`{3,})([A-Za-z0-9_+#.-]*)")

/** One quote: a single fenced block is code, anything else is prose. */
private fun quotedContext(quote: String): PromptToken.Context {
    // The skill step ran over the quote too; a `(name)` in it was only ever text.
    val body = if (SKILL_START in quote) replaceSkillTokens(quote) else quote
    val lines = body.split('\n')
    val open = lines.first().let(FENCE_OPEN::matchEntire)
    if (open != null && lines.size >= 3 && lines.last() == open.groupValues[1]) {
        val code = lines.subList(1, lines.size - 1).joinToString("\n")
        if (code.jsTrim().isNotEmpty()) return PromptToken.Context(code, open.groupValues[2])
    }
    return PromptToken.Context(body, null)
}

/** `unescapeMarker`: a typed marker loses the one backslash the send added. */
private fun unescapedMarker(slashes: Int, digits: String): String? =
    if (slashes == 0) null else "\\".repeat(slashes - 1) + "[Context $digits]"

private const val MARKER_OPEN = "[Context "

/** Each `\*[Context N]` through [edit]; null keeps it. A backslash run is read once, however long. */
private inline fun replaceMarkers(text: String, edit: (slashes: Int, digits: String) -> String?): String {
    val out = StringBuilder(text.length)
    var i = 0
    while (true) {
        val open = text.indexOf(MARKER_OPEN, i)
        if (open < 0) break
        val from = open + MARKER_OPEN.length
        var close = from
        while (close < text.length && text[close] in '0'..'9') close += 1
        if (close == from || text.getOrNull(close) != ']') {
            out.append(text, i, from)
            i = from
            continue
        }
        var run = open
        while (run > i && text[run - 1] == '\\') run -= 1
        out.append(text, i, run)
        out.append(edit(open - run, text.substring(from, close)) ?: text.substring(run, close + 1))
        i = close + 1
    }
    return out.append(text, i, text.length).toString()
}

// ----- Files and tools --------------------------------------------------------------------------

/** `restoreToolTokens`: a tool's instruction text, this host's or a 0.4 one's, as its pill. */
private fun restoreToolPills(text: String): String {
    if (" MCP server)" !in text) return text
    return TOOL_WIRE_TEXT.entries.fold(text) { shown, (id, wire) ->
        val pill = PromptToken.Tool(id).raw
        shown.replace(wire, pill).replace(wire.replace("troupe MCP server", "termul MCP server"), pill)
    }
}

/** `unambiguousFilePaths`: the linked files by name, without a name that two paths share. */
private fun unambiguousFilePaths(blocks: List<ContentBlock>): Map<String, String> {
    val paths = LinkedHashMap<String, MutableSet<String>>()
    for (block in blocks) {
        if (block !is ContentBlock.ResourceLink || block.name.isEmpty()) continue
        paths.getOrPut(block.name) { LinkedHashSet() }.add(fileUrlToPath(block.uri) ?: continue)
    }
    return paths.filterValues { it.size == 1 }.mapValues { it.value.single() }
}

/** `restoreFileTokens`: each `(name)` of a linked file as its pill. */
private fun restoreFilePills(text: String, files: Map<String, String>): String {
    if (files.isEmpty()) return text
    return replaceParenthesised(text) { open ->
        files.entries.firstOrNull { (name, _) -> text.startsWith(name, open + 1) && text.getOrNull(open + 1 + name.length) == ')' }
            ?.let { (name, path) -> PromptToken.File(name, path).raw to open + name.length + 2 }
    }
}

/** The path of a `file://` address (`/C:/x` as `C:/x`); null for another scheme or a broken escape. */
internal fun fileUrlToPath(uri: String): String? {
    if (!uri.startsWith("file://")) return null
    val path = decodeUri(uri.substring("file://".length), keep = URI_RESERVED) ?: return null
    val drive = path.length >= 3 && path[0] == '/' && (path[1] in 'a'..'z' || path[1] in 'A'..'Z') && path[2] == ':'
    return if (drive) path.substring(1) else path
}
