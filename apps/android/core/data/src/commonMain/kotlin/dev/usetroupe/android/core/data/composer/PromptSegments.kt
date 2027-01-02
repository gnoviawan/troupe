package dev.usetroupe.android.core.data.composer

/**
 * One pill of a prompt. [raw] is the token the display string carries, byte for byte what the PWA's
 * composer writes (`lib/composer/doc-to-prompt.ts` `docToDisplayText`), so a prompt sent from either
 * client draws the same chips on both.
 */
sealed interface PromptToken {
    val raw: String

    /** The readable name the draft and the bubble draw, without its glyph. Never holds a sentinel. */
    val label: String

    /** An agent skill; its path is looked up at send time. */
    data class Skill(val name: String) : PromptToken {
        /** The pad block is always written (`SKILL_PAD_DEFAULT`), as the PWA re-emits it on every save. */
        override val raw: String get() = "$SKILL_START$name$SKILL_END$SKILL_PAD_START$SKILL_PAD_CHAR$SKILL_PAD_END"
        override val label: String get() = name
    }

    /** An agent command. It reads `/name` on the wire. */
    data class Command(val name: String) : PromptToken {
        override val raw: String get() = "$CMD_START$name$CMD_END"
        override val label: String get() = "/$name"
    }

    /** A project file, or a folder when [absPath] ends with `/` (`isFolderTokenPath`). */
    data class File(val display: String, val absPath: String) : PromptToken {
        val isFolder: Boolean get() = absPath.endsWith('/')
        override val raw: String get() = "$FILE_START$display$UNIT_SEP$absPath$FILE_END"
        override val label: String get() = display
    }

    /** Text the user quoted from a reply on another client. [language] is set only for code. */
    data class Context(val text: String, val language: String?) : PromptToken {
        override val raw: String
            get() = "$CONTEXT_START${language?.let { "$it$UNIT_SEP" }.orEmpty()}${encodeUriComponent(text)}$CONTEXT_END"
        override val label: String get() = "Context " + preview

        /** The muted end of [label] (`selectionContextPreview(text, 24)`). */
        val preview: String
            get() = text.collapseJsWhitespace().jsTrim().let { if (it.length > PREVIEW_CHARS) it.take(PREVIEW_CHARS - 1).trimEnd() + "\u2026" else it }
    }

    /** Another chat of this computer. */
    data class Conversation(val title: String, val sessionId: String) : PromptToken {
        override val raw: String get() = "$CONV_START$title$UNIT_SEP$sessionId$CONV_END"
        override val label: String get() = title

        companion object {
            /** The pill of a picked chat: its title on one line, without a character that would end the pill (`conversationToken`). */
            fun of(title: String, sessionId: String): Conversation {
                fun clean(value: String) = value.filterNot { isPromptSentinel(it) || it == UNIT_SEP }
                return Conversation(clean(title).collapseJsWhitespace().jsTrim().ifEmpty { "Untitled chat" }, clean(sessionId))
            }
        }
    }

    /** One of the host's own tools ([TOOL_LABELS]). */
    data class Tool(val id: String) : PromptToken {
        override val raw: String get() = "$TOOL_START$id$TOOL_END"
        override val label: String get() = TOOL_LABELS[id] ?: id
    }

    /** Layers of the project's canvas, picked on another client. */
    data class Canvas(override val label: String, val ids: List<String>) : PromptToken {
        override val raw: String get() = "$CANVAS_START$label$UNIT_SEP${ids.joinToString(",")}$CANVAS_END"
    }

    /** A note, picked on another client. */
    data class Note(override val label: String, val noteId: String) : PromptToken {
        override val raw: String get() = "$NOTE_START$label$UNIT_SEP$noteId$NOTE_END"
    }
}

private const val SKILL_PAD_CHAR = '\u2007'
private const val PREVIEW_CHARS = 24

/** A run of a prompt: plain text, or one pill. */
sealed interface PromptSegment {
    data class Text(val text: String) : PromptSegment
    data class Token(val token: PromptToken) : PromptSegment
}

/** Any of the private-use characters that mark a pill (`SENTINEL_RE`). They must never be drawn. */
fun isPromptSentinel(c: Char): Boolean = c in SKILL_START..NOTE_END

/** [value] without any sentinel left in it. Text that never held one is returned as is. */
private fun dropSentinels(value: String): String = if (value.none(::isPromptSentinel)) value else value.filterNot(::isPromptSentinel)

/**
 * [value] split into the text and pills a screen draws. Unlike the wire functions, which keep a
 * malformed token as the PWA does, this drops stray sentinels: no private-use character reaches a
 * text run.
 */
fun parsePromptSegments(value: String): List<PromptSegment> {
    if (value.isEmpty()) return emptyList()
    if (value.none(::isPromptSentinel)) return listOf(PromptSegment.Text(value))
    val out = ArrayList<PromptSegment>()
    val text = StringBuilder()
    fun flush() {
        if (text.isNotEmpty()) out += PromptSegment.Text(text.toString())
        text.setLength(0)
    }
    var i = 0
    while (i < value.length) {
        val start = value[i]
        if (!isPromptSentinel(start)) {
            text.append(start)
            i += 1
            continue
        }
        // Sentinels come in start/end pairs, so a start is even and its end is the next code.
        val close = (i + 1 until value.length).firstOrNull { isPromptSentinel(value[it]) }
        if ((start - SKILL_START) % 2 != 0 || close == null || value[close] != start + 1) {
            i += 1
            continue
        }
        val inner = value.substring(i + 1, close)
        val token = decodeToken(start, inner)
        when {
            token != null -> {
                flush()
                out += PromptSegment.Token(token)
            }
            start != SKILL_PAD_START -> text.append(inner.filterNot { it == UNIT_SEP })
        }
        i = close + 1
    }
    flush()
    return out
}

private fun decodeToken(start: Char, inner: String): PromptToken? = when (start) {
    SKILL_START -> inner.takeIf { it.isNotEmpty() }?.let(PromptToken::Skill)
    CMD_START -> inner.takeIf { it.isNotEmpty() }?.let(PromptToken::Command)
    FILE_START -> {
        val sep = inner.indexOf(UNIT_SEP)
        if (sep <= 0 || sep == inner.length - 1) null else PromptToken.File(inner.substring(0, sep), inner.substring(sep + 1))
    }
    CONTEXT_START -> decodeContext(inner)
    CONV_START -> decodeConversation(inner)
    TOOL_START -> inner.takeIf { it in TOOL_LABELS }?.let(PromptToken::Tool)
    CANVAS_START -> decodeCanvas(inner)
    NOTE_START -> decodeNote(inner)
    else -> null
}

/** The pills of [value], in order. */
internal fun promptTokens(value: String): List<PromptToken> =
    parsePromptSegments(value).mapNotNull { (it as? PromptSegment.Token)?.token }

/**
 * One readable line's worth of a prompt for a queue row (`previewQueuedPrompt`,
 * `prompt-queue-utils.ts:25-37`): `/name`, `(name)`, `(display)`, `[Context 1]`.
 */
fun promptPreviewText(value: String): String =
    dropSentinels(sanitizeDisplayText(replaceSelectionContextsWithMarkers(value))).jsTrim()

/**
 * A chat title made from a prompt (`deriveTitle`, `acp-history-persistence.ts:441-455`): as
 * [promptPreviewText], but a tool pill reads as its label. A title with no pill is unchanged.
 */
fun promptTitleText(title: String): String =
    if (title.none(::isPromptSentinel)) title else promptPreviewText(replaceToolTokens(title, TOOL_LABELS))

/** What Copy, Share and a quote take from a prompt (`ChatMessage.tsx:463`): quotes spelled out, pills readable. */
fun promptCopyText(value: String): String {
    val quoted = serializeSelectionContexts(value)
    return if (quoted.none(::isPromptSentinel)) quoted else dropSentinels(sanitizeDisplayText(quoted))
}

/**
 * The text the agent receives for a display string (`composerWireText`, `lib/composer/wire-text.ts`).
 * The phone cannot read a canvas or the notes store, so those pills carry the labels the PWA uses when
 * it cannot either. So does a chat, until [withChats] has read it.
 */
fun composerWireText(value: String, skills: List<SkillRef>): String {
    val readable = replaceFileTokens(replaceCommandTokens(serializeSelectionContexts(value)))
    val conversations = replaceConversationTokens(readable) { chatWireLabel(it, ChatGap.Unavailable) }
    val canvas = replaceCanvasTokens(conversations) {
        "(canvas: ${escapeWireLabel(it.label, "canvas")}, details unavailable: the canvas is not open [troupe-canvas:${it.ids.joinToString(",")}])"
    }
    val notes = replaceNoteTokens(canvas) { "(note: ${escapeWireLabel(it.label, "note")} [troupe-note:${it.noteId}])" }
    return frameSkills(skills, replaceSkillTokens(replaceToolTokens(notes)).jsTrim())
}

/** One more backslash in each `(kind: ` a label holds, so it cannot end its own wire label (`escapeLabel`). */
private fun escapeWireLabel(label: String, kind: String): String =
    Regex("\\($kind(\\\\*): ").replace(label) { "($kind\\${it.groupValues[1]}: " }
