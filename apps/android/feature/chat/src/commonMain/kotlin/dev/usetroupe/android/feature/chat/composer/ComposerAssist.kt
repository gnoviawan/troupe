package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.MentionTrigger
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptToken
import dev.usetroupe.android.core.data.composer.Scored
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.SlashTrigger
import dev.usetroupe.android.core.data.composer.TroupeTool
import dev.usetroupe.android.core.data.composer.chatItems
import dev.usetroupe.android.core.data.composer.commandItems
import dev.usetroupe.android.core.data.composer.findMentionTrigger
import dev.usetroupe.android.core.data.composer.findSlashTrigger
import dev.usetroupe.android.core.data.composer.rankByFields
import dev.usetroupe.android.core.data.composer.skillItems
import dev.usetroupe.android.core.data.composer.toolItems
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.model.AvailableCommand
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.feature.chat.connectors.ConnectorsUiState

/** The `/search/file-names` answer behind the `@` menu and the sheet's Files and chats, for one query. */
@Immutable
sealed interface FileSearch {
    /** A bare `@`: nothing searched yet. */
    data object Idle : FileSearch

    @Immutable
    data class Loading(val query: String) : FileSearch

    @Immutable
    data class Done(val query: String, val files: List<FileMention>) : FileSearch

    @Immutable
    data class Failed(val query: String, val failure: AssistFailure) : FileSearch

    /** A quick chat: there is no project folder to search. */
    data object NoProject : FileSearch
}

/** Why a menu's host read failed. The host's own words go to the log, never to the screen. */
enum class AssistFailure {
    /** An older host refuses the route, so asking again cannot help. */
    HostTooOld,
    Failed,
}

/** A page of the `+` sheet, behind the row of its name. */
enum class AddPage(val title: String) {
    Mention("Files and chats"),
    Connectors("Connectors"),
    Skills("Skills and commands"),
    Tools("Troupe tools"),
}

/** The sheet's page and search text, a dismissed menu and the attach refusal: what this device keeps. */
@Immutable
data class AssistLocal(
    /** The page open in the sheet; null is its first view. */
    val page: AddPage? = null,
    /** The search text of [page]. */
    val sheetQuery: String = "",
    /** The draft offset of the `@` or `/` whose menu Back closed; typing elsewhere opens menus again. */
    val dismissedAt: Int? = null,
    /** Why the last pick was not attached, shown over the editor until the next edit. */
    val notice: String? = null,
    /** How many picks were refused: the same words can come twice, and are said twice. */
    val refusals: Int = 0,
    /** The picks that are still on their way to this phone, by id. Nothing is sent without them. */
    val adding: List<String> = emptyList(),
    /** The id of the attachment open in its preview. */
    val openAttachment: String? = null,
    /**
     * The draft came by itself (a kept draft, a message that did not go out), so its `@` or `/` opens
     * no menu, and its files do not open the composer, until the user edits it or moves the caret.
     */
    val untouched: Boolean = false,
)

/**
 * What the `+` sheet and the `@` and `/` menus offer. The wiring fills the session's [commands],
 * the host's [skills] and the [files] for the query of the `@` or of the sheet; [local] is the
 * device's own state.
 */
@Immutable
data class ComposerAssist(
    /** The project the `@` menu searches, by name ("A file from troupe-web"). */
    val projectName: String? = null,
    /** False when there is no folder to search (a quick chat with no project). */
    val canMention: Boolean = false,
    /** The chat has not started, so a project can still be picked for it. */
    val canPickProject: Boolean = false,
    val commands: List<AvailableCommand> = emptyList(),
    val skills: List<AgentSkill> = emptyList(),
    /** Set when `GET /skills` failed; the `/` menu and the sheet say so under the commands. */
    val skillsFailure: AssistFailure? = null,
    /** No chat session yet (new chat): the agent has listed no commands, so only skills show. */
    val beforeSession: Boolean = false,
    val files: FileSearch = FileSearch.Idle,
    /** The files the project changed since its last commit, for a mention without a query. */
    val changed: List<FileMention> = emptyList(),
    /** The other chats of the computer, newest first. */
    val chats: List<ChatMention> = emptyList(),
    /** Whose files and chats these are; null while unknown. */
    val computerName: String? = null,
    /** The computer's connectors for the next chat, or for the open one; null hides their row. */
    val connectors: ConnectorsUiState? = null,
    val local: AssistLocal = AssistLocal(),
) {
    /** The sheet's skills and commands for its search field. */
    val sheetSections: List<SlashSection> get() = bestFirst(itemSections(local.sheetQuery))

    /** How many skills and commands there are. */
    val itemCount: Int get() = itemSections("").sumOf { it?.value?.rows?.size ?: 0 }

    /** The sheet's files for its search field. */
    val sheetFiles: FileSearch get() = searchFor(local.sheetQuery.trim())

    /** The changed files for its search field, until the answer for all of the project is there. */
    val sheetChanged: List<FileMention> get() = local.sheetQuery.trim().let { query -> changed.filter { it.path.contains(query, ignoreCase = true) } }

    /** The sheet's chats for its search field. */
    val sheetChats: List<ChatMention> get() = chatItems(chats, local.sheetQuery)

    /**
     * The menu the caret opens in [draft], unless Back closed it. [picker] adds its Model and
     * option values (Effort, Mode, ...) to the `/` menu.
     */
    fun inlineMenu(draft: ComposerDraft, picker: ModelPickerState): InlineMenu? {
        if (local.untouched) return null
        val caret = draft.caret ?: return null
        val text = draft.triggerText
        findMentionTrigger(text, caret)?.let { trigger ->
            if (trigger.start == local.dismissedAt) return null
            return InlineMenu.Mention(trigger, searchFor(trigger.query), chatItems(chats, trigger.query).take(MENU_CHATS))
        }
        val slash = findSlashTrigger(text, caret) ?: return null
        if (slash.start == local.dismissedAt) return null
        return InlineMenu.Slash(slash, slashSections(slash.filter, picker))
    }

    /**
     * The `/` menu's sections for [filter] (`slash-menu-model.ts` `buildSlashSections`): Skills,
     * Commands, then Model and each choice option of [picker] (Effort, Mode, ...), then Troupe's own
     * tools, which the desktop keeps in its `+` menu. A filter ranks
     * the rows of a section, then the sections by their best row, so a weak hit on a skill never
     * sits above the exact name of a model. A risky mode is left out: it asks first, which only the
     * agent sheet does. Empty sections are dropped. While another agent takes over next, the settings of
     * this one are left out: they would not reach that message.
     */
    fun slashSections(filter: String, picker: ModelPickerState): List<SlashSection> {
        val models = (picker.models as? ModelListState.Loaded)?.let { loaded ->
            section("Model", rankByFields(loaded.models, filter, names = { listOf(it.name, "model") })) { model ->
                val current = model.id == loaded.currentModelId
                SlashRow.Control(
                    key = "model:${model.id}",
                    label = model.name,
                    hint = model.description,
                    selected = current,
                    icon = ControlIcon.Model,
                    event = if (current) null else ModelPickerEvent.SelectModel(model.id),
                )
            }
        }
        val options = picker.options.filterIsInstance<AgentOption.Choice>().map { option ->
            val choices = option.choices.filter { !it.unavailable && !(option.isMode && isRiskyMode(picker.modeAgent, it.value)) }
            section(option.label, rankByFields(choices, filter, names = { listOf(it.name, option.label) })) { choice ->
                SlashRow.Control(
                    key = "option:${option.id}=${choice.value}",
                    label = if (option.isMode) modeChipLabel(choice.value, choice.name) else choice.name,
                    hint = if (option.isMode) modeDetail(picker.modeAgent, choice.value, choice.description) else choice.description,
                    selected = choice.value == option.value,
                    icon = if (option.isMode) ControlIcon.Mode(choice.value) else ControlIcon.Option,
                    event = optionPick(option, choice.value, picker.modeAgent),
                )
            }
        }
        val settings = (listOf(models) + options).takeIf { picker.armedId == null }.orEmpty()
        return bestFirst(itemSections(filter) + settings + section(AddPage.Tools.title, toolItems(filter), SlashRow::Tool))
    }

    private fun itemSections(filter: String): List<Scored<SlashSection>?> = listOf(
        section("Skills", skillItems(skills, filter), SlashRow::Item),
        section("Commands", commandItems(commands, skills, filter), SlashRow::Item),
    )

    /** The search state for [query]: an answer for an older query still reads as loading. */
    private fun searchFor(query: String): FileSearch = when {
        !canMention -> FileSearch.NoProject
        query.isEmpty() -> FileSearch.Idle
        files is FileSearch.Done && files.query == query -> files
        files is FileSearch.Failed && files.query == query -> files
        else -> FileSearch.Loading(query)
    }
}

/** The menu shown above the composer while the caret is in an `@` or a `/` word. */
@Immutable
sealed interface InlineMenu {
    @Immutable
    data class Mention(val trigger: MentionTrigger, val search: FileSearch, val chats: List<ChatMention> = emptyList()) : InlineMenu

    @Immutable
    data class Slash(val trigger: SlashTrigger, val sections: List<SlashSection>) : InlineMenu {
        val rows: List<SlashRow> get() = sections.flatMap { it.rows }
    }
}

/** The chats the `@` menu lists (`mention-menu-model.ts` shows five before a panel of its own). */
private const val MENU_CHATS = 5

/** One headed group of the `/` menu: Skills, Commands, Model, Effort, Mode, Troupe tools. */
@Immutable
data class SlashSection(val heading: String, val rows: List<SlashRow>)

/** One `/` menu row: a skill or command that goes in as a pill, or a value the pick sets on the chat. */
@Immutable
sealed interface SlashRow {
    val key: String

    @Immutable
    data class Item(val item: SlashItem) : SlashRow {
        override val key: String get() = item.key
    }

    /** One of Troupe's own tools; it goes in as a pill too. */
    @Immutable
    data class Tool(val tool: TroupeTool) : SlashRow {
        override val key: String get() = "tool:${tool.id}"
    }

    /**
     * A Model or option value. A pick takes the `/` word out and sends [event] to the picker;
     * the current value ([selected]) has no event.
     */
    @Immutable
    data class Control(
        override val key: String,
        val label: String,
        val hint: String?,
        val selected: Boolean,
        val icon: ControlIcon,
        val event: ModelPickerEvent?,
    ) : SlashRow
}

/** The glyph of a [SlashRow.Control]. */
@Immutable
sealed interface ControlIcon {
    data object Model : ControlIcon

    data object Option : ControlIcon

    data class Mode(val modeId: String) : ControlIcon
}

/** A section of ranked rows, scored by its best one; null when nothing matched. */
private fun <T> section(heading: String, ranked: List<Scored<T>>, row: (T) -> SlashRow): Scored<SlashSection>? =
    ranked.firstOrNull()?.let { best -> Scored(SlashSection(heading, ranked.map { row(it.value) }), best.score) }

/** The sections best first, ties in list order. */
private fun bestFirst(sections: List<Scored<SlashSection>?>): List<SlashSection> =
    sections.filterNotNull().sortedByDescending { it.score }.map { it.value }

/** The system pickers behind the sheet's first rows. */
enum class AttachSource {
    Photo,
    Camera,
    File,
}

/** Events from the `+` sheet, the `@` and `/` menus and the attachment chips; all local. */
sealed interface AssistEvent {
    /** With a [pick], what came of that one. It is for the draft that still waits for it, and for no other. */
    data class Attach(val attachment: PendingAttachment, val pick: String? = null) : AssistEvent
    data class Refused(val message: String, val pick: String? = null) : AssistEvent

    /** A file was picked that takes a while to come. */
    data class Adding(val pick: String) : AssistEvent

    /** Nobody waits for it any more. */
    data class StopAdding(val pick: String) : AssistEvent

    /** The page it was picked on went away before it came. */
    data class Left(val pick: String) : AssistEvent
    data class RemoveAttachment(val id: String) : AssistEvent

    /** A tap on an attachment: it opens as it will in the sent message. */
    data class OpenAttachment(val id: String) : AssistEvent
    data object CloseAttachment : AssistEvent
    data class PickFile(val mention: FileMention) : AssistEvent
    data class PickChat(val mention: ChatMention) : AssistEvent
    /** A skill or command; [trigger] is the `/` word a menu pick replaces, null from the sheet. */
    data class PickSlash(val item: SlashItem, val trigger: SlashTrigger?) : AssistEvent

    /** One of Troupe's own tools; [trigger] as in [PickSlash]. */
    data class PickTool(val tool: TroupeTool, val trigger: SlashTrigger?) : AssistEvent

    /** A Model or option row of the `/` menu: its `/` word goes; the picker gets the row's event. */
    data class PickControl(val trigger: SlashTrigger) : AssistEvent
    data class SheetQuery(val query: String) : AssistEvent

    /** A row of the sheet opens its page; null goes back to the first view. */
    data class OpenPage(val page: AddPage?) : AssistEvent

    /** A switch or a button of the Connectors page; the view model runs it. */
    data class Connectors(val event: ConnectorEvent) : AssistEvent

    /** Back over an open menu. */
    data object DismissMenu : AssistEvent

    /** "Pick a project" in the `@` menu of a chat that has none. */
    data object PickProject : AssistEvent

    /** Ask the host again after a failed read; the view model runs it. */
    data object RetrySkills : AssistEvent
    data object RetrySearch : AssistEvent

    /** The pick goes into the draft, so the sheet it came from closes. */
    val closesSheet: Boolean get() = this is PickSlash || this is PickFile || this is PickChat || this is PickTool
}

/** The draft and local state after [event]. */
data class AssistResult(val draft: ComposerDraft, val local: AssistLocal)

fun ComposerAssist.reduce(draft: ComposerDraft, event: AssistEvent): AssistResult = after(draft, event).let {
    if (event.closesSheet || event == AssistEvent.PickProject) it.copy(local = it.local.copy(page = null, sheetQuery = "", untouched = false)) else it
}

/** The state once [pick] is there, or null when it is not waited for here: it was taken back, or is for another draft. */
private fun ComposerAssist.waiting(pick: String?): AssistLocal? =
    if (pick == null) local else local.copy(adding = local.adding - pick).takeIf { pick in local.adding }

private fun ComposerAssist.after(draft: ComposerDraft, event: AssistEvent): AssistResult = when (event) {
    is AssistEvent.Attach -> waiting(event.pick)?.let { AssistResult(draft.copy(attachments = draft.attachments + event.attachment), it.copy(notice = null, untouched = false)) } ?: AssistResult(draft, local)
    is AssistEvent.Refused -> waiting(event.pick)?.let { AssistResult(draft, it.copy(notice = event.message, refusals = local.refusals + 1)) } ?: AssistResult(draft, local)
    is AssistEvent.Adding -> AssistResult(draft, local.copy(adding = local.adding + event.pick, notice = null, untouched = false))
    is AssistEvent.StopAdding -> AssistResult(draft, local.copy(adding = local.adding - event.pick))
    is AssistEvent.Left -> AssistResult(draft, local.copy(adding = local.adding - event.pick))
    is AssistEvent.RemoveAttachment ->
        AssistResult(draft.copy(attachments = draft.attachments.filterNot { it.id == event.id }), local.copy(notice = null))
    is AssistEvent.OpenAttachment -> AssistResult(draft, local.copy(openAttachment = event.id))
    AssistEvent.CloseAttachment -> AssistResult(draft, local.copy(openAttachment = null))
    is AssistEvent.PickFile -> AssistResult(draft.mention(event.mention.token), local.copy(dismissedAt = null, notice = null))
    is AssistEvent.PickChat -> AssistResult(draft.mention(event.mention.token), local.copy(dismissedAt = null, notice = null))
    is AssistEvent.PickTool -> AssistResult(
        event.trigger?.let { draft.pick(it.start, it.end, event.tool.token) } ?: draft.pickAtCaret(event.tool.token),
        local.copy(dismissedAt = null, notice = null),
    )
    is AssistEvent.PickSlash -> pickSlash(draft, event.item, event.trigger)
    is AssistEvent.PickControl ->
        AssistResult(draft.replace(event.trigger.start, event.trigger.end, ""), local.copy(dismissedAt = null))
    is AssistEvent.SheetQuery -> AssistResult(draft, local.copy(sheetQuery = event.query))
    is AssistEvent.OpenPage -> AssistResult(draft, local.copy(page = event.page, sheetQuery = ""))
    AssistEvent.DismissMenu -> {
        val at = draft.caret?.let { caret ->
            findMentionTrigger(draft.triggerText, caret)?.start ?: findSlashTrigger(draft.triggerText, caret)?.start
        } ?: local.dismissedAt
        AssistResult(draft, local.copy(dismissedAt = at))
    }
    AssistEvent.PickProject, AssistEvent.RetrySkills, AssistEvent.RetrySearch, is AssistEvent.Connectors -> AssistResult(draft, local)
}

/** [token] in place of the `@` word at the caret, or at the caret when there is none. */
private fun ComposerDraft.mention(token: PromptToken): ComposerDraft {
    val trigger = caret?.let { findMentionTrigger(triggerText, it) } ?: return pickAtCaret(token)
    return pick(trigger.start, trigger.end, token)
}

/** [token] in place of the selection, spaced from the word before it. */
private fun ComposerDraft.pickAtCaret(token: PromptToken): ComposerDraft {
    val from = minOf(selectionStart, selectionEnd).coerceIn(0, text.length)
    val to = maxOf(selectionStart, selectionEnd).coerceIn(from, text.length)
    if (from == 0 || text[from - 1].isWhitespace()) return pick(from, to, token)
    return replace(from, to, " ").let { it.pick(it.selectionStart, it.selectionStart, token) }
}

/**
 * A skill or command goes in as a pill. From the `/` menu it takes the [trigger] word's place; from
 * the sheet ([trigger] null) it goes first, in place of a half-typed `/word`, since an agent runs a
 * command only as the first word. A skill then goes after a command that is already there.
 *
 * A prompt runs one command, so a second pick is refused with the PWA's words
 * (`use-chat-composer.ts` `handleSelect`) and the draft stays.
 */
private fun ComposerAssist.pickSlash(draft: ComposerDraft, item: SlashItem, trigger: SlashTrigger?): AssistResult {
    if (item is SlashItem.Command && draft.hasCommand) {
        return AssistResult(draft, local.copy(dismissedAt = trigger?.start ?: local.dismissedAt, notice = ONE_COMMAND, refusals = local.refusals + 1))
    }
    val token = when (item) {
        is SlashItem.Skill -> PromptToken.Skill(item.name)
        is SlashItem.Command -> PromptToken.Command(item.name)
    }
    val edited = if (trigger != null) {
        draft.pick(trigger.start, trigger.end, token)
    } else {
        val command = draft.tokens.firstOrNull()?.takeIf { it.token is PromptToken.Command && draft.text.substring(0, it.start).isBlank() }
        val typed = draft.triggerText
        when {
            command != null -> (command.end + if (typed.getOrNull(command.end) == ' ') 1 else 0).let { draft.pick(it, it, token) }
            typed.startsWith("/") -> {
                val end = typed.indexOfFirst { it.isWhitespace() }.let { if (it < 0) typed.length else it }
                draft.pick(0, if (typed.getOrNull(end) == ' ') end + 1 else end, token)
            }
            else -> draft.pick(0, 0, token)
        }
    }
    val paths = if (item is SlashItem.Skill) edited.skillPaths + (item.name to item.path) else edited.skillPaths
    return AssistResult(edited.copy(skillPaths = paths), local.copy(dismissedAt = null, notice = null))
}

/** `use-chat-composer.ts` `handleSelect`: the toast for a second command. */
internal const val ONE_COMMAND = "This message already has a command."

/**
 * A typed edit: a dismissed menu stays closed only while its trigger is still there, and the
 * attach refusal goes away.
 */
fun ComposerAssist.afterEdit(draft: ComposerDraft): AssistLocal {
    val dismissed = local.dismissedAt ?: return local.copy(notice = null, untouched = false)
    val stillThere = draft.triggerText.getOrNull(dismissed).let { it == '@' || it == '/' }
    return local.copy(notice = null, dismissedAt = dismissed.takeIf { stillThere }, untouched = false)
}
