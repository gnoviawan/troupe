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

/** One row of the `/` menu and of the sheet's Commands list. */
sealed interface SlashItem {
    val name: String
    val description: String

    /** An agent command (`commands_update` `availableCommands`); a pick inserts `/name` and the wire keeps it. */
    data class Command(override val name: String, override val description: String, val hint: String? = null) : SlashItem

    /** An installed skill (`GET /skills`); a pick cites [path] in the prompt. */
    data class Skill(override val name: String, override val description: String, val path: String) : SlashItem
}

/** The skills that match [filter] by name or description, best first. */
fun skillItems(skills: List<AgentSkill>, filter: String): List<Scored<SlashItem.Skill>> {
    val rows = skills.filter { it.name.isNotBlank() && it.path.isNotBlank() }.map { SlashItem.Skill(it.name, it.description, it.path) }
    return rankByFields(rows, filter, names = { listOf(it.name) }, detail = { it.description })
}

/**
 * The agent's commands that match [filter] by name or description, best first. A command that
 * repeats one of the installed [skills], by name or as `skill:<name>`, is left out so the skill is
 * listed once (`slash-menu-model.ts` `buildSlashSections`).
 */
fun commandItems(commands: List<AvailableCommand>, skills: List<AgentSkill>, filter: String): List<Scored<SlashItem.Command>> {
    val skillNames = skills.map { it.name.trim().lowercase() }.filter { it.isNotEmpty() }.toSet()
    val rows = commands
        .filter { command -> command.name.lowercase().let { it !in skillNames && it.removePrefix(SKILL_PREFIX) !in skillNames } }
        .map { SlashItem.Command(it.name, it.description, it.hint) }
    return rankByFields(rows, filter, names = { listOf(it.name) }, detail = { it.description })
}

private const val SKILL_PREFIX = "skill:"

/** One of the host's own tools, as the `/` menu and the sheet list it (`TERMUL_TOOLS`, `lib/composer/termul-tools.ts`). */
data class TroupeTool(val id: String, val label: String, val description: String) {
    val token: PromptToken.Tool get() = PromptToken.Tool(id)
}

/** The desktop's five, in its order. A pick asks the agent to use the tool, in the next message only. */
val TROUPE_TOOLS: List<TroupeTool> = listOf(
    TroupeTool("browser", "Browser", "Open, click and read pages"),
    TroupeTool("canvas", "Canvas", "Design on the project canvas"),
    TroupeTool("comu", "Computer Use", "Use desktop apps in the background"),
    TroupeTool("automations", "Automations", "Schedule work that repeats"),
    TroupeTool("orchestrate", "Orchestrate", "Hand parts of the task to other agents"),
)

/** The tools whose name or description has [filter] in it, best first. Letters with gaps do not count: every `/` word would find one. */
fun toolItems(filter: String): List<Scored<TroupeTool>> {
    val word = foldSpaces(filter.trim())
    val tools = TROUPE_TOOLS.filter { it.label.contains(word, ignoreCase = true) || it.description.contains(word, ignoreCase = true) }
    return rankByFields(tools, filter, names = { listOf(it.label) }, detail = { it.description })
}

/** Another chat a message can name. [place] is its project, or "Quick chat". */
data class ChatMention(val id: String, val title: String, val place: String) {
    val token: PromptToken.Conversation get() = PromptToken.Conversation.of(title, id)
}

/** The chats that match [filter] by title, best first; without one, [chats] as they are. */
fun chatItems(chats: List<ChatMention>, filter: String): List<ChatMention> =
    rankByFields(chats, filter, names = { listOf(it.title) }).map { it.value }

/**
 * The `@` menu rows from a `/search/file-names` answer (`GET /search/file-names?root=&query=`,
 * `src-tauri/src/web/router/mod.rs:283`, `search_api.rs` `file_names`): at most
 * [MAX_FILE_RESULTS] files, then at most [MAX_FOLDER_RESULTS] folders, ignored paths last in each
 * (`use-composer-mentions.ts` `capMatches`). Each hit's root-relative path becomes the mention's
 * path and, joined to [root], its absolute path; a folder keeps a trailing `/` on both
 * (`toMentionMatch`), which is how a send tells it from a file.
 */
fun fileMentions(root: String, hits: List<FileNameHit>): List<FileMention> {
    val base = root.trimEnd('/')
    val files = hits.filter { !it.isDirectory }.sortedBy { it.ignored }.take(MAX_FILE_RESULTS)
        .map { FileMention(path = it.path, absPath = "$base/${it.path}") }
    val folders = hits.filter { it.isDirectory }.sortedBy { it.ignored }.take(MAX_FOLDER_RESULTS)
        .map { hit -> hit.path.trimEnd('/').let { FileMention(path = "$it/", absPath = "$base/$it/") } }
    return files + folders
}

/**
 * The indices of [text] the menu draws bold for [query]: the first case-insensitive run of the
 * whole query, else its letters in order (a fuzzy hit). A space and a dash are the same letter, as
 * in [commandScore]. Empty when the query does not match.
 */
fun matchedIndices(text: String, query: String): List<Int> {
    val q = foldSpaces(query.trim())
    if (q.isEmpty()) return emptyList()
    val name = foldSpaces(text)
    val at = name.indexOf(q, ignoreCase = true)
    if (at >= 0) return (at until at + q.length).toList()
    val out = ArrayList<Int>(q.length)
    var from = 0
    for (c in q) {
        val i = (from until name.length).firstOrNull { name[it].equals(c, ignoreCase = true) } ?: return emptyList()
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
