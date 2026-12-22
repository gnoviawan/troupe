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
 * The `/` word the caret sits in (`slash-menu-model.ts` `findSlashTrigger`): a `/` at the start or
 * after whitespace, then non-space characters up to the caret. [filter] is the text after the `/`.
 * A `/` inside a word (a path like `src/app`) opens nothing.
 */
data class SlashTrigger(val start: Int, val end: Int, val filter: String)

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
    if (caret <= 0 || caret > text.length || text[caret - 1].isWhitespace()) return null
    var start = caret - 1
    while (start > 0 && !text[start - 1].isWhitespace()) start--
    if (text[start] != '/') return null
    return SlashTrigger(start, caret, text.substring(start + 1, caret))
}

/** Replaces the `@word` with `@[display] ` and puts the caret after the space. */
fun applyMention(text: String, trigger: MentionTrigger, display: String): TextEdit {
    val insert = "@$display "
    val rest = text.substring(trigger.end).let { if (it.startsWith(" ")) it.substring(1) else it }
    return TextEdit(text.substring(0, trigger.start) + insert + rest, trigger.start + insert.length)
}

/**
 * Writes `/[name] ` for a pick (`slash-menu-model.ts` `applyCommandToInput`). From the `/` menu it
 * replaces the [trigger] word where it is; from the sheet ([trigger] null) it replaces a leading
 * `/word` or goes before the text, since a command only runs as the first word. The caret goes
 * after the space.
 */
fun applySlash(text: String, name: String, trigger: SlashTrigger? = null): TextEdit {
    val insert = "/$name "
    if (trigger != null) {
        val rest = text.substring(trigger.end).let { if (it.startsWith(" ")) it.substring(1) else it }
        return TextEdit(text.substring(0, trigger.start) + insert + rest, trigger.start + insert.length)
    }
    val rest = if (text.startsWith("/")) {
        val end = text.indexOfFirst { it.isWhitespace() }.let { if (it < 0) text.length else it }
        text.substring(end).trimStart(' ')
    } else {
        text
    }
    return TextEdit(insert + rest, insert.length)
}

/** Removes the [trigger] word, as a pick that writes no text does (a Model or Mode row). */
fun clearSlash(text: String, trigger: SlashTrigger): TextEdit {
    val rest = text.substring(trigger.end).removePrefix(" ")
    return TextEdit(text.substring(0, trigger.start) + rest, trigger.start)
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
 * The `/` menu rows for [filter]: the skills, then the agent's commands (`slash-menu-model.ts`
 * `buildSlashSections`). A command that repeats an installed skill, by name or as
 * `skill:<name>`, is left out so the skill is listed once. The filter matches name or
 * description, case-insensitive.
 */
fun slashItems(commands: List<AvailableCommand>, skills: List<AgentSkill>, filter: String): List<SlashItem> {
    val skillNames = skills.map { it.name.trim().lowercase() }.filter { it.isNotEmpty() }.toSet()
    val skillRows = skills
        .filter { it.name.isNotBlank() && it.path.isNotBlank() }
        .filter { matches(filter, it.name, it.description) }
        .map { SlashItem.Skill(it.name, it.description, it.path) }
    val commandRows = commands
        .filter { command -> command.name.lowercase().let { it !in skillNames && it.removePrefix(SKILL_PREFIX) !in skillNames } }
        .filter { matches(filter, it.name, it.description) }
        .map { SlashItem.Command(it.name, it.description, it.hint) }
    return skillRows + commandRows
}

private const val SKILL_PREFIX = "skill:"

private fun matches(filter: String, vararg fields: String): Boolean {
    val f = filter.trim().lowercase()
    return f.isEmpty() || fields.any { it.lowercase().contains(f) }
}

/**
 * The `@` menu rows from a `/search/file-names` answer (`GET /search/file-names?root=&query=`,
 * `src-tauri/src/web/router/mod.rs:283`, `search_api.rs` `file_names`): at most
 * [MAX_FILE_RESULTS] files, then at most [MAX_FOLDER_RESULTS] folders, ignored paths last in each
 * (`use-composer-mentions.ts` `capMatches`). Each hit's root-relative path becomes the mention's
 * display and, joined to [root], its absolute path; a folder keeps a trailing `/` on both
 * (`toMentionMatch`), which is how a send tells it from a file.
 */
fun fileMentions(root: String, hits: List<FileNameHit>): List<FileMention> {
    val base = root.trimEnd('/')
    val files = hits.filter { !it.isDirectory }.sortedBy { it.ignored }.take(MAX_FILE_RESULTS)
        .map { FileMention(display = it.path, absPath = "$base/${it.path}") }
    val folders = hits.filter { it.isDirectory }.sortedBy { it.ignored }.take(MAX_FOLDER_RESULTS)
        .map { hit -> hit.path.trimEnd('/').let { FileMention(display = "$it/", absPath = "$base/$it/") } }
    return files + folders
}

/**
 * The indices of [text] the menu draws bold for [query]: the first case-insensitive run of the
 * whole query, else its letters in order (a fuzzy hit). Empty when the query does not match.
 */
fun matchedIndices(text: String, query: String): List<Int> {
    val q = query.trim()
    if (q.isEmpty()) return emptyList()
    val at = text.indexOf(q, ignoreCase = true)
    if (at >= 0) return (at until at + q.length).toList()
    val out = ArrayList<Int>(q.length)
    var from = 0
    for (c in q) {
        val i = (from until text.length).firstOrNull { text[it].equals(c, ignoreCase = true) } ?: return emptyList()
        out += i
        from = i + 1
    }
    return out
}

/** `mention-menu-model.ts` `MAX_FOLDER_RESULTS`. */
const val MAX_FOLDER_RESULTS: Int = 20

/** `use-composer-mentions.ts` `MAX_RESULTS`. */
const val MAX_FILE_RESULTS: Int = 100

/** The search debounce (`use-composer-mentions.ts` `DEBOUNCE_SHORT` / `DEBOUNCE_LONG`): longer for a short query. */
fun mentionDebounceMs(query: String): Long = if (query.length >= 3) 90L else 180L
