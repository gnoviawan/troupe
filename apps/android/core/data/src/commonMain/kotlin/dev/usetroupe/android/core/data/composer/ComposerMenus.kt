package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.FileNameHit
import dev.usetroupe.android.core.model.AvailableCommand

/**
 * The `@` word the caret sits in (`components/chat/mention-menu-model.ts` `activeMentionToken`):
 * an `@` at the start or after whitespace, then non-space characters up to [end]. [query] is the
 * text after the `@`, empty for a bare `@`.
 */
data class MentionTrigger(val start: Int, val end: Int, val query: String)

/**
 * The `/` word at the very start of the draft while the caret is in it. Commands only run as the
 * first word of a prompt, so a `/` later in the text is just text.
 */
data class SlashTrigger(val end: Int, val filter: String)

/** A text edit's result: the new text and where the caret goes. */
data class TextEdit(val text: String, val caret: Int)

fun findMentionTrigger(text: String, caret: Int): MentionTrigger? {
    if (caret <= 0 || caret > text.length) return null
    var at = caret - 1
    while (at >= 0 && text[at] != '@' && !text[at].isWhitespace()) at--
    if (at < 0 || text[at] != '@') return null
    if (at > 0 && !text[at - 1].isWhitespace()) return null
    var end = at + 1
    while (end < text.length && !text[end].isWhitespace() && text[end] != '@') end++
    if (caret > end) return null
    return MentionTrigger(at, end, text.substring(at + 1, caret))
}

fun findSlashTrigger(text: String, caret: Int): SlashTrigger? {
    if (!text.startsWith("/") || caret <= 0) return null
    val end = text.indexOfFirst { it.isWhitespace() }.let { if (it < 0) text.length else it }
    if (caret > end) return null
    return SlashTrigger(end, text.substring(1, caret))
}

/** Replaces the `@word` with `@[display] ` and puts the caret after the space. */
fun applyMention(text: String, trigger: MentionTrigger, display: String): TextEdit {
    val insert = "@$display "
    val rest = text.substring(trigger.end).let { if (it.startsWith(" ")) it.substring(1) else it }
    return TextEdit(text.substring(0, trigger.start) + insert + rest, trigger.start + insert.length)
}

/**
 * Puts `/[name] ` first in the draft (`slash-menu-model.ts` `applyCommandToInput`): it replaces a
 * leading `/word`, or goes before the text when there is none, so a pick from the sheet works on
 * any draft. The caret goes after the space.
 */
fun applySlash(text: String, name: String): TextEdit {
    val insert = "/$name "
    val rest = if (text.startsWith("/")) {
        val end = text.indexOfFirst { it.isWhitespace() }.let { if (it < 0) text.length else it }
        text.substring(end).trimStart(' ')
    } else {
        text
    }
    return TextEdit(insert + rest, insert.length)
}

/** One row of the `/` menu and of the sheet's Commands list. */
sealed interface SlashItem {
    val name: String
    val description: String

    /** An agent command (`commands_update` `availableCommands`); a pick inserts `/name` and the wire keeps it. */
    data class Command(override val name: String, override val description: String, val hint: String? = null) : SlashItem

    /** An installed skill (`GET /skills`); a pick cites [path] in the prompt. */
    data class Skill(override val name: String, override val description: String, val path: String) : SlashItem
}

/**
 * The `/` menu rows for [filter]: the agent's commands, then the skills (mockup `c-attach`). A
 * command that repeats an installed skill, by name or as `skill:<name>`, is left out so the skill
 * is listed once (`slash-menu-model.ts` `buildSlashSections`). The filter matches name or
 * description, case-insensitive.
 */
fun slashItems(commands: List<AvailableCommand>, skills: List<AgentSkill>, filter: String): List<SlashItem> {
    val skillNames = skills.map { it.name.trim().lowercase() }.filter { it.isNotEmpty() }.toSet()
    val commandRows = commands
        .filter { command -> command.name.lowercase().let { it !in skillNames && it.removePrefix(SKILL_PREFIX) !in skillNames } }
        .filter { matches(filter, it.name, it.description) }
        .map { SlashItem.Command(it.name, it.description, it.hint) }
    val skillRows = skills
        .filter { it.name.isNotBlank() && it.path.isNotBlank() }
        .filter { matches(filter, it.name, it.description) }
        .map { SlashItem.Skill(it.name, it.description, it.path) }
    return commandRows + skillRows
}

private const val SKILL_PREFIX = "skill:"

private fun matches(filter: String, vararg fields: String): Boolean {
    val f = filter.trim().lowercase()
    return f.isEmpty() || fields.any { it.lowercase().contains(f) }
}

/**
 * The `@` menu rows from a `/search/file-names` answer: files only, at most [MAX_FILE_RESULTS],
 * ignored paths last. Each hit's root-relative path becomes the mention's display and, joined to
 * [root], its absolute path (`use-composer-mentions.ts` `absPath: root/path`).
 */
fun fileMentions(root: String, hits: List<FileNameHit>): List<FileMention> =
    hits.filter { !it.isDirectory }
        .sortedBy { it.ignored }
        .take(MAX_FILE_RESULTS)
        .map { FileMention(display = it.path, absPath = root.trimEnd('/') + "/" + it.path) }

/** `use-composer-mentions.ts` `MAX_RESULTS`. */
const val MAX_FILE_RESULTS: Int = 100

/** The search debounce (`use-composer-mentions.ts` `DEBOUNCE_SHORT` / `DEBOUNCE_LONG`): longer for a short query. */
fun mentionDebounceMs(query: String): Long = if (query.length >= 3) 90L else 180L
