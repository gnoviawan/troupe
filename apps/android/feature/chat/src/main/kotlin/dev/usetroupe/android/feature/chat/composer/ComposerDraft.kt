package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptSegment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.composePrompt
import dev.usetroupe.android.core.data.composer.isPromptSentinel
import dev.usetroupe.android.core.data.composer.parsePromptSegments
import dev.usetroupe.android.core.data.composer.promptCopyText
import dev.usetroupe.android.core.data.workspace.AgentSkill

/** A pill in the draft: `[start, end)` of [ComposerDraft.text] is its label. */
@Immutable
data class DraftToken(val start: Int, val end: Int, val token: PromptToken) {
    fun shift(by: Int): DraftToken = copy(start = start + by, end = end + by)

    /** True when [offset] is strictly between the label's first and last character. */
    fun holds(offset: Int): Boolean = offset in start + 1 until end
}

/**
 * The composer draft. [text] is what the user sees and what the keyboard, the clipboard and TalkBack
 * read, so it never holds a pill sentinel; [tokens] say which ranges of it are picked commands,
 * skills and files. A range is one unit: every edit goes through [withText] or [replace], which take
 * a pill whole or leave it whole, and [displayText] writes the sentinels for a send.
 */
@Immutable
data class ComposerDraft(
    val text: String = "",
    val selectionStart: Int = text.length,
    val selectionEnd: Int = selectionStart,
    val attachments: List<PendingAttachment> = emptyList(),
    val tokens: List<DraftToken> = emptyList(),
    /** Skill paths from the picks, by name (`skillPathsRef`); a send falls back to the live skills list. */
    val skillPaths: Map<String, String> = emptyMap(),
    /** The words were a message already, which did not go out: Send makes them one again and never an answer. */
    val meant: Boolean = false,
) {
    /** Nothing to send: no text and no attachment. */
    val isBlank: Boolean get() = text.isBlank() && attachments.isEmpty()

    /** The caret, or null while a range is selected (no menu opens on a selection). */
    val caret: Int? get() = selectionEnd.takeIf { it == selectionStart }

    val hasCommand: Boolean get() = tokens.any { it.token is PromptToken.Command }

    /**
     * [text] with each pill blanked out, for finding the `@` or `/` word at the caret: a picked
     * `/review` opens no menu, and a pill's edge counts as a word boundary
     * (`skill-tokens.ts` `isComposerTriggerBoundary`). Offsets match [text].
     */
    val triggerText: String
        get() {
            if (tokens.isEmpty()) return text
            val out = StringBuilder(text)
            for (t in tokens) for (i in t.start until t.end) out[i] = ' '
            return out.toString()
        }

    /** The draft as the wire and the user bubble carry it: pills as sentinel tokens (`docToDisplayText`). */
    fun displayText(): String {
        if (tokens.isEmpty()) return text
        val out = StringBuilder()
        var last = 0
        for (t in tokens) {
            out.append(text, last, t.start).append(t.token.raw)
            last = t.end
        }
        return out.append(text, last, text.length).toString()
    }

    /** The draft with its pills in readable form, for a place that takes words only. */
    fun readableText(): String = promptCopyText(displayText())

    /** What a send carries. [skills] is the live list, for a pill whose path this draft never saw. */
    fun prompt(skills: List<AgentSkill> = emptyList()): ComposeResult =
        composePrompt(displayText(), attachments, skills.associate { it.name to it.path } + skillPaths)

    /**
     * The draft after the field reports [next]. The field says only what the text became, so the
     * edited range is found by comparing: a pill the edit removes or cuts goes whole, and later pills
     * move with their text. [undone] is the pills this exact text had before, for an undo that brings
     * one back.
     *
     * An autocorrect that would rewrite part of a pill is refused: the draft is returned as it was.
     */
    fun withText(
        next: String,
        selectionStart: Int = next.length,
        selectionEnd: Int = selectionStart,
        undone: List<DraftToken> = emptyList(),
    ): ComposerDraft {
        if (next == text) return select(selectionStart, selectionEnd)
        val edit = editTo(next, maxOf(selectionStart, selectionEnd))
        val caretEdit = caret != null
        val backspace = caretEdit && edit.insert.isEmpty() && edit.end == caret && edit.end - edit.start == 1
        if (caretEdit && edit.insert.isNotEmpty() && tokens.any { it.holds(edit.start) || it.holds(edit.end) }) return this
        // Backspace after the space a pick leaves takes the pill with it (`ChatComposerEditor.tsx:137-180`).
        val pill = tokens.takeIf { backspace && text[edit.start] == ' ' }?.firstOrNull { it.end == edit.start }
        val clean = if (edit.insert.any(::isPromptSentinel)) promptCopyText(edit.insert) else edit.insert
        val restored = undone.filter { it.start >= edit.start && it.end <= edit.start + clean.length }.map { it.shift(-edit.start) }
        val edited = replace(pill?.start ?: edit.start, edit.end, clean, restored)
        return if (edited.text == next) edited.select(selectionStart, selectionEnd) else edited
    }

    /**
     * `[from, to)` becomes [insert], whose own pills are [inserted] (offsets into [insert]). A pill
     * the range cuts goes whole. The caret lands after the insert.
     */
    fun replace(from: Int, to: Int, insert: String, inserted: List<DraftToken> = emptyList()): ComposerDraft {
        var start = from.coerceIn(0, text.length)
        var end = to.coerceIn(start, text.length)
        if (start == end) {
            tokens.firstOrNull { it.holds(start) }?.let { start = it.end; end = it.end }
        } else {
            val cut = tokens.filter { it.start < end && it.end > start }
            if (cut.isNotEmpty()) {
                start = minOf(start, cut.first().start)
                end = maxOf(end, cut.last().end)
            }
        }
        val caret = start + insert.length
        return copy(
            text = text.substring(0, start) + insert + text.substring(end),
            selectionStart = caret,
            selectionEnd = caret,
            tokens = tokens.filter { it.end <= start } +
                inserted.map { it.shift(start) } +
                tokens.filter { it.start >= end }.map { it.shift(caret - end) },
        )
    }

    /** [token] and a space in place of `[from, to)`, as a menu pick writes it (`insertSkillToken`). */
    fun pick(from: Int, to: Int, token: PromptToken): ComposerDraft =
        replace(from, to, token.label + " ", listOf(DraftToken(0, token.label.length, token)))

    /** [token] and a space after everything typed, spaced from the word or pill before it. */
    fun pickAtEnd(token: PromptToken): ComposerDraft {
        val gap = if (text.isEmpty() || text.last().isWhitespace()) "" else " "
        return replace(text.length, text.length, gap + token.label + " ", listOf(DraftToken(0, token.label.length, token).shift(gap.length)))
    }

    /** [insert] at the selection, replacing it, with the caret after it. */
    fun insert(insert: String): ComposerDraft = replace(minOf(selectionStart, selectionEnd), maxOf(selectionStart, selectionEnd), insert)

    /** Dictated [words] at the selection, spaced from the word before and the word or pill after (chat spec v2 H2). */
    fun insertDictation(words: String): ComposerDraft {
        val start = minOf(selectionStart, selectionEnd).coerceIn(0, text.length)
        val end = maxOf(selectionStart, selectionEnd).coerceIn(start, text.length)
        val before = if (start > 0 && !text[start - 1].isWhitespace()) " " else ""
        val touches = tokens.any { it.start == end } || text.getOrNull(end)?.isLetterOrDigit() == true
        return insert(before + words + if (touches) " " else "")
    }

    /** Dictated [words] behind everything that is there, for a composer that left while it listened. */
    fun dictatedBehind(words: String): ComposerDraft = copy(selectionStart = text.length, selectionEnd = text.length).insertDictation(words)

    /** [extra] after the draft on a new line (the queue's Edit). */
    fun appendBlock(extra: ComposerDraft): ComposerDraft {
        val kept = if (text.isBlank()) 0 else text.trimEnd().length
        val gap = if (kept == 0) "" else "\n"
        return replace(kept, text.length, gap + extra.text, extra.tokens.map { it.shift(gap.length) })
            .copy(skillPaths = skillPaths + extra.skillPaths)
    }

    /** The selection moved to `[start, end)`, kept out of every pill. */
    private fun select(start: Int, end: Int): ComposerDraft {
        val s = start.coerceIn(0, text.length)
        val e = end.coerceIn(0, text.length)
        if (s == e) return snap(s, selectionEnd, null).let { copy(selectionStart = it, selectionEnd = it) }
        return copy(
            selectionStart = snap(s, selectionStart, outward = if (s < e) -1 else 1),
            selectionEnd = snap(e, selectionEnd, outward = if (s < e) 1 else -1),
        )
    }

    /**
     * [at] moved to an edge of the pill it is inside. One step from an edge crosses the pill, so arrow
     * keys pass over it. Otherwise a selection end grows [outward] to take the pill, and a caret goes
     * to the nearer edge.
     */
    private fun snap(at: Int, before: Int, outward: Int?): Int {
        val pill = tokens.firstOrNull { it.holds(at) } ?: return at
        return when {
            before == pill.start && at == pill.start + 1 -> pill.end
            before == pill.end && at == pill.end - 1 -> pill.start
            outward != null -> if (outward < 0) pill.start else pill.end
            else -> if (at - pill.start < pill.end - at) pill.start else pill.end
        }
    }

    private class Edit(val start: Int, val end: Int, val insert: String)

    /** The one replacement that turns [text] into [next], whose caret is at [caretAfter]. */
    private fun editTo(next: String, caretAfter: Int): Edit {
        val from = minOf(selectionStart, selectionEnd)
        val to = maxOf(selectionStart, selectionEnd)
        val tail = text.length - to
        // A selection was typed over, pasted over or cut: comparing alone could keep a pill whose
        // label the new text starts with.
        if (from < to && next.length >= from + tail && next.startsWith(text.substring(0, from)) && next.endsWith(text.substring(to))) {
            return Edit(from, to, next.substring(from, next.length - tail))
        }
        // Text after the new caret was not typed, so match the end first and only up to there.
        val shorter = minOf(text.length, next.length)
        val afterCaret = (next.length - caretAfter).coerceIn(0, shorter)
        var suffix = 0
        while (suffix < afterCaret && text[text.length - 1 - suffix] == next[next.length - 1 - suffix]) suffix++
        var prefix = 0
        while (prefix < shorter - suffix && text[prefix] == next[prefix]) prefix++
        return Edit(prefix, text.length - suffix, next.substring(prefix, next.length - suffix))
    }

    companion object {
        /** A sent or queued prompt back in the composer with its pills (edit and resend, queue Edit). */
        fun fromDisplay(display: String): ComposerDraft {
            val text = StringBuilder()
            val tokens = ArrayList<DraftToken>()
            var contexts = 0
            for (segment in parsePromptSegments(display)) when (segment) {
                is PromptSegment.Text -> text.append(segment.text)
                is PromptSegment.Token -> {
                    // Numbered by their order in the message, as the agent reads them (`[Context 1]`).
                    val label = (segment.token as? PromptToken.Context)?.let { "Context ${++contexts} ${it.preview}" } ?: segment.token.label
                    tokens += DraftToken(text.length, text.length + label.length, segment.token)
                    text.append(label)
                }
            }
            return ComposerDraft(text.toString(), tokens = tokens)
        }
    }
}
