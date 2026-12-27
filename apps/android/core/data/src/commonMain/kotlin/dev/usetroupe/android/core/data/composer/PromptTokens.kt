package dev.usetroupe.android.core.data.composer

/*
 * The composer's inline pill tokens and their readable forms: `sanitizeDisplayText`
 * (`lib/skill-tokens.ts` with `lib/composer/{tool,canvas,note}-tokens.ts`) and
 * `serializeSelectionContexts` (`lib/composer/selection-context.ts`). A token is
 * `start<payload>end` with private-use sentinels; malformed tokens stay as text here, exactly as
 * the PWA parsers leave them. `PromptSegments.kt` is the parser a screen draws from.
 */

internal const val SKILL_START = '\uE000'
internal const val SKILL_END = '\uE001'
internal const val SKILL_PAD_START = '\uE002'
internal const val SKILL_PAD_END = '\uE003'
internal const val CMD_START = '\uE004'
internal const val CMD_END = '\uE005'
internal const val FILE_START = '\uE006'
internal const val FILE_END = '\uE007'
internal const val CONTEXT_START = '\uE008'
internal const val CONTEXT_END = '\uE009'
internal const val CONV_START = '\uE00A'
internal const val CONV_END = '\uE00B'
internal const val TOOL_START = '\uE00C'
internal const val TOOL_END = '\uE00D'
internal const val CANVAS_START = '\uE00E'
internal const val CANVAS_END = '\uE00F'
internal const val NOTE_START = '\uE010'
internal const val NOTE_END = '\uE011'
internal const val UNIT_SEP = '\u001F'

/** JavaScript's `\s` class and `String.prototype.trim` set; Kotlin's `isWhitespace` differs both ways. */
fun Char.isJsWhitespace(): Boolean = when (this) {
    '\t', '\n', '\u000B', '\u000C', '\r', ' ', '\u00A0', '\u1680',
    '\u2028', '\u2029', '\u202F', '\u205F', '\u3000', '\uFEFF',
    -> true
    else -> this in '\u2000'..'\u200A'
}

fun String.jsTrim(): String = trim { it.isJsWhitespace() }

private fun String.jsTrimStart(): String = trimStart { it.isJsWhitespace() }

/** `value.replace(/\s+/g, ' ')`. */
fun String.collapseJsWhitespace(): String {
    val out = StringBuilder(length)
    var inRun = false
    for (c in this) {
        if (c.isJsWhitespace()) {
            if (!inRun) out.append(' ')
            inRun = true
        } else {
            out.append(c)
            inRun = false
        }
    }
    return out.toString()
}

/** Every pill token in its readable wire form (`sanitizeDisplayText`, `skill-tokens.ts:461-471`). */
fun sanitizeDisplayText(value: String): String =
    replaceNoteTokens(
        replaceCanvasTokens(
            replaceToolTokens(replaceConversationTokens(replaceFileTokens(replaceSkillTokens(replaceCommandTokens(value))))),
        ),
    )

/** `\uE004name\uE005` becomes `/name`; every leftover command sentinel is dropped (`replaceCommandTokensInline`). */
internal fun replaceCommandTokens(value: String): String {
    val out = StringBuilder(value.length)
    var i = 0
    while (i < value.length) {
        if (value[i] != CMD_START) {
            out.append(value[i])
            i += 1
            continue
        }
        val end = value.indexOf(CMD_END, i + 1)
        if (end == -1) {
            out.append(value, i, value.length)
            break
        }
        val name = value.substring(i + 1, end)
        if (name.isEmpty()) out.append(value, i, end + 1) else out.append('/').append(name)
        i = end + 1
    }
    return out.toString().filter { it != CMD_START && it != CMD_END }
}

/** `\uE000name\uE001` plus an optional `\uE002pad\uE003` block becomes `(name)` (`replaceSkillTokensInline`). */
internal fun replaceSkillTokens(value: String): String {
    val out = StringBuilder(value.length)
    var i = 0
    while (i < value.length) {
        if (value[i] != SKILL_START) {
            out.append(value[i])
            i += 1
            continue
        }
        val end = value.indexOf(SKILL_END, i + 1)
        if (end == -1) {
            out.append(value, i, value.length)
            break
        }
        val name = value.substring(i + 1, end)
        if (name.isEmpty()) {
            out.append(value, i, end + 1)
            i = end + 1
            continue
        }
        var cursor = end + 1
        if (cursor < value.length && value[cursor] == SKILL_PAD_START) {
            val padEnd = value.indexOf(SKILL_PAD_END, cursor + 1)
            if (padEnd != -1) cursor = padEnd + 1
        }
        out.append('(').append(name).append(')')
        i = cursor
    }
    return out.toString()
}

/** `\uE006display\u001Fpath\uE007` becomes `(display)`, or the bare display for a folder (`replaceFileTokensInline`). */
internal fun replaceFileTokens(value: String): String {
    val out = StringBuilder(value.length)
    var i = 0
    while (i < value.length) {
        if (value[i] != FILE_START) {
            out.append(value[i])
            i += 1
            continue
        }
        val end = value.indexOf(FILE_END, i + 1)
        if (end == -1) {
            out.append(value, i, value.length)
            break
        }
        val inner = value.substring(i + 1, end)
        val sep = inner.indexOf(UNIT_SEP)
        val display = if (sep == -1) "" else inner.substring(0, sep)
        val absPath = if (sep == -1) "" else inner.substring(sep + 1)
        when {
            display.isEmpty() || absPath.isEmpty() -> out.append(value, i, end + 1)
            absPath.endsWith('/') -> out.append(display)
            else -> out.append('(').append(display).append(')')
        }
        i = end + 1
    }
    return out.toString()
}

/**
 * The scan the conversation, canvas and note parsers share: each `start…end` pair is handed to
 * [label]; null keeps the raw token. An unclosed start ends the scan with the rest as text.
 */
private inline fun replacePairs(value: String, start: Char, end: Char, label: (inner: String) -> String?): String {
    val out = StringBuilder(value.length)
    var i = 0
    while (i < value.length) {
        val open = value.indexOf(start, i)
        if (open == -1) break
        val close = value.indexOf(end, open + 1)
        if (close == -1) break
        out.append(value, i, open)
        val replacement = label(value.substring(open + 1, close))
        if (replacement == null) out.append(value, open, close + 1) else out.append(replacement)
        i = close + 1
    }
    out.append(value, i, value.length)
    return out.toString()
}

/** `\uE00Atitle\u001Fid\uE00B` becomes its [label] (`replaceConversationTokensInline`). */
internal fun replaceConversationTokens(
    value: String,
    label: (PromptToken.Conversation) -> String = { "(conversation: ${it.title})" },
): String = replacePairs(value, CONV_START, CONV_END) { inner -> decodeConversation(inner)?.let(label) }

internal fun decodeConversation(inner: String): PromptToken.Conversation? {
    val sep = inner.indexOf(UNIT_SEP)
    if (sep <= 0 || sep == inner.length - 1) return null
    return PromptToken.Conversation(inner.substring(0, sep), inner.substring(sep + 1))
}

/** `TERMUL_TOOLS` wire text by id (`lib/composer/termul-tools.ts`). */
internal val TOOL_WIRE_TEXT = mapOf(
    "browser" to "the browser tool",
    "canvas" to "the canvas tools",
    "comu" to "the computer use tools",
    "automations" to "the automation tools",
    "orchestrate" to "the subagent tools",
).mapValues { (_, tools) -> "(Use $tools from the troupe MCP server)" }

/** `TERMUL_TOOLS` labels by id: what a tool pill and a chat title show. */
internal val TOOL_LABELS = mapOf(
    "browser" to "Browser",
    "canvas" to "Canvas",
    "comu" to "Computer Use",
    "automations" to "Automations",
    "orchestrate" to "Orchestrate",
)

/**
 * `\uE00Cid\uE00D` becomes the tool's [text]; an unknown id stays as text, and a start with no
 * end before the next start is dropped (`replaceToolTokensInline`, `tool-tokens.ts`).
 */
internal fun replaceToolTokens(value: String, text: Map<String, String> = TOOL_WIRE_TEXT): String {
    if (TOOL_START !in value && TOOL_END !in value) return value
    val out = StringBuilder(value.length)
    var i = 0
    while (i < value.length) {
        val start = value.indexOf(TOOL_START, i)
        if (start == -1) break
        out.append(value, i, start)
        val end = value.indexOf(TOOL_END, start + 1)
        val nextStart = value.indexOf(TOOL_START, start + 1)
        if (end == -1 || (nextStart != -1 && nextStart < end)) {
            i = start + 1
            continue
        }
        val id = value.substring(start + 1, end)
        out.append(text[id] ?: id)
        i = end + 1
    }
    out.append(value, i, value.length)
    // Tool wire text holds no sentinel, so stripping the joined output equals stripping each text run.
    return out.toString().filter { it != TOOL_START && it != TOOL_END }
}

private fun isAsciiDigits(value: String, maxLength: Int): Boolean =
    value.length in 1..maxLength && value.all { it in '0'..'9' }

/** `isCanvasId`: 1-20 digits, no leading zero, within u64. */
private fun isCanvasId(id: String): Boolean =
    isAsciiDigits(id, 20) && (id == "0" || !id.startsWith('0')) && id.toULongOrNull() != null

/** `\uE00Elabel\u001Fids\uE00F` becomes its [label] (`replaceCanvasTokensInline`, `canvas-tokens.ts`). */
internal fun replaceCanvasTokens(value: String, label: (PromptToken.Canvas) -> String = { it.label }): String {
    if (CANVAS_START !in value) return value
    return replacePairs(value, CANVAS_START, CANVAS_END) { inner -> decodeCanvas(inner)?.let(label) }
}

internal fun decodeCanvas(inner: String): PromptToken.Canvas? {
    val sep = inner.lastIndexOf(UNIT_SEP)
    if (sep <= 0) return null
    return canvasIds(inner.substring(sep + 1))?.let { PromptToken.Canvas(inner.substring(0, sep), it) }
}

/** The layer ids of a comma list, or null when any of them is not one or stands twice. */
internal fun canvasIds(list: String): List<String>? {
    val raw = list.split(',')
    val ids = raw.map { it.jsTrim() }.filter(::isCanvasId).distinct()
    return ids.takeIf { it.size == raw.size }
}

internal fun isNoteIdChar(c: Char): Boolean = c in 'A'..'Z' || c in 'a'..'z' || c in '0'..'9' || c == '_' || c == '-'

internal fun isNoteId(id: String): Boolean = id.length in 1..64 && id.all(::isNoteIdChar)

/** `\uE010label\u001Fid\uE011` becomes its [label] (`replaceNoteTokensInline`, `note-tokens.ts`). */
internal fun replaceNoteTokens(value: String, label: (PromptToken.Note) -> String = { it.label }): String {
    if (NOTE_START !in value) return value
    return replacePairs(value, NOTE_START, NOTE_END) { inner -> decodeNote(inner)?.let(label) }
}

internal fun decodeNote(inner: String): PromptToken.Note? {
    val sep = inner.lastIndexOf(UNIT_SEP)
    if (sep <= 0) return null
    val id = inner.substring(sep + 1)
    return if (isNoteId(id)) PromptToken.Note(inner.substring(0, sep), id) else null
}

internal const val CONTEXT_LABEL_SUFFIX = " (selected from the conversation):"

/** No pill holds another's opening, so a run of openings that never close is read once. */
internal val ANY_TOKEN = Regex(
    "[\uE000\uE002\uE004\uE006\uE008\uE00A\uE00C\uE00E\uE010]" +
        "[^\uE000-\uE011]*" +
        "[\uE001\uE003\uE005\uE007\uE009\uE00B\uE00D\uE00F\uE011]",
)
private val TYPED_MARKER = Regex("""(\\*)\[Context (\d+)\]""")
private val BACKTICK_RUN = Regex("`+")

private fun hexValue(c: Char): Int = when (c) {
    in '0'..'9' -> c - '0'
    in 'a'..'f' -> c - 'a' + 10
    in 'A'..'F' -> c - 'A' + 10
    else -> -1
}

private fun percentByte(s: String, k: Int): Int {
    if (k + 2 >= s.length || s[k] != '%') return -1
    val hi = hexValue(s[k + 1])
    val lo = hexValue(s[k + 2])
    return if (hi < 0 || lo < 0) -1 else hi * 16 + lo
}

/** What JavaScript's `decodeURI` leaves escaped. */
internal const val URI_RESERVED = ";/?:@&=+$,#"

/**
 * JavaScript `decodeURIComponent`, null where it throws `URIError` (bad escape or invalid UTF-8).
 * An escape of a character in [keep] stays as written, which with [URI_RESERVED] is `decodeURI`.
 */
internal fun decodeUri(s: String, keep: String = ""): String? {
    val out = StringBuilder(s.length)
    var k = 0
    while (k < s.length) {
        if (s[k] != '%') {
            out.append(s[k])
            k += 1
            continue
        }
        val lead = percentByte(s, k)
        if (lead < 0) return null
        k += 3
        if ((lead and 0x80) == 0) {
            if (lead.toChar() in keep) out.append(s, k - 3, k) else out.append(lead.toChar())
            continue
        }
        val count = when {
            (lead and 0xE0) == 0xC0 -> 2
            (lead and 0xF0) == 0xE0 -> 3
            (lead and 0xF8) == 0xF0 -> 4
            else -> return null
        }
        var codePoint = lead and (0xFF shr (count + 1))
        repeat(count - 1) {
            val next = percentByte(s, k)
            if (next < 0 || (next and 0xC0) != 0x80) return null
            codePoint = (codePoint shl 6) or (next and 0x3F)
            k += 3
        }
        val min = when (count) {
            2 -> 0x80
            3 -> 0x800
            else -> 0x10000
        }
        if (codePoint < min || codePoint > 0x10FFFF || codePoint in 0xD800..0xDFFF) return null
        if (codePoint < 0x10000) {
            out.append(codePoint.toChar())
        } else {
            out.append((0xD7C0 + (codePoint shr 10)).toChar()).append((0xDC00 + (codePoint and 0x3FF)).toChar())
        }
    }
    return out.toString()
}

internal fun decodeContext(inner: String): PromptToken.Context? {
    val sep = inner.indexOf(UNIT_SEP)
    val text = decodeUri(if (sep == -1) inner else inner.substring(sep + 1)) ?: return null
    if (text.isEmpty()) return null
    return PromptToken.Context(text, if (sep == -1) null else inner.substring(0, sep))
}

private fun escapeMarkers(text: String): String =
    TYPED_MARKER.replace(text) { "\\" + it.groupValues[1] + "[Context " + it.groupValues[2] + "]" }

/** One more backslash before each typed `[Context N]`, outside other pill tokens (`escapeTypedMarkers`). */
private fun escapeTypedMarkers(text: String): String {
    val out = StringBuilder(text.length)
    var last = 0
    for (match in ANY_TOKEN.findAll(text)) {
        out.append(escapeMarkers(text.substring(last, match.range.first))).append(match.value)
        last = match.range.last + 1
    }
    return out.append(escapeMarkers(text.substring(last))).toString()
}

private fun fenceFor(code: String): String {
    val longest = BACKTICK_RUN.findAll(code).maxOfOrNull { it.value.length } ?: 0
    return "`".repeat(maxOf(3, longest + 1))
}

private fun quoteBlock(context: PromptToken.Context, index: Int): String {
    val body = if (context.language == null) {
        context.text
    } else {
        val fence = fenceFor(context.text)
        "$fence${context.language}\n${context.text}\n$fence"
    }
    val quoted = body.split('\n').joinToString("\n") { if (it.isEmpty()) ">" else "> $it" }
    return "Context $index$CONTEXT_LABEL_SUFFIX\n$quoted"
}

/** Each selection context becomes its `[Context N]` marker (`replaceSelectionContextsWithMarkers`). */
internal fun replaceSelectionContextsWithMarkers(value: String): String {
    var n = 0
    return replacePairs(value, CONTEXT_START, CONTEXT_END) { inner -> decodeContext(inner)?.let { "[Context ${++n}]" } }
}

/**
 * The prompt text for a display string: one quoted block per selection-context chip, each chip a
 * `[Context N]` marker in the sentence, other pill tokens kept (`serializeSelectionContexts`).
 */
fun serializeSelectionContexts(value: String): String {
    val sentence = StringBuilder()
    val contexts = ArrayList<PromptToken.Context>()
    val text = StringBuilder()
    fun flushText() {
        if (text.isNotEmpty()) sentence.append(escapeTypedMarkers(text.toString()))
        text.setLength(0)
    }
    var i = 0
    while (i < value.length) {
        val start = value.indexOf(CONTEXT_START, i)
        if (start == -1) {
            text.append(value, i, value.length)
            break
        }
        text.append(value, i, start)
        val end = value.indexOf(CONTEXT_END, start + 1)
        if (end == -1) {
            text.append(value, start, value.length)
            break
        }
        val context = decodeContext(value.substring(start + 1, end))
        if (context == null) {
            text.append(value, start, end + 1)
        } else {
            flushText()
            contexts += context
            sentence.append("[Context ${contexts.size}]")
        }
        i = end + 1
    }
    flushText()
    if (contexts.isEmpty()) return if (CONTEXT_LABEL_SUFFIX in value) escapeTypedMarkers(value) else value
    val trimmed = sentence.toString().jsTrim()
    val preamble = contexts.mapIndexed { index, context -> quoteBlock(context, index + 1) }.joinToString("\n\n")
    if (trimmed.startsWith(CMD_START)) {
        val end = trimmed.indexOf(CMD_END)
        if (end != -1) {
            return "${trimmed.substring(0, end + 1)}\n\n$preamble\n\n${trimmed.substring(end + 1).jsTrimStart()}"
        }
    }
    return "$preamble\n\n$trimmed"
}
