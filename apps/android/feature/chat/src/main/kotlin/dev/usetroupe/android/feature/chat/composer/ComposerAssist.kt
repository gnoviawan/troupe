package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.MentionTrigger
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SkillRef
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.SlashTrigger
import dev.usetroupe.android.core.data.composer.applyMention
import dev.usetroupe.android.core.data.composer.applySlash
import dev.usetroupe.android.core.data.composer.findMentionTrigger
import dev.usetroupe.android.core.data.composer.findSlashTrigger
import dev.usetroupe.android.core.data.composer.slashItems
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.model.AvailableCommand

/** The `/search/file-names` answer behind the `@` menu, for one query. */
@Immutable
sealed interface FileSearch {
    /** A bare `@`: nothing searched yet. */
    data object Idle : FileSearch

    @Immutable
    data class Loading(val query: String) : FileSearch

    @Immutable
    data class Done(val query: String, val files: List<FileMention>) : FileSearch

    @Immutable
    data class Failed(val query: String, val message: String) : FileSearch
}

/** The sheet's search text, a dismissed menu and the attach refusal: what this device keeps. */
@Immutable
data class AssistLocal(
    val sheetQuery: String = "",
    /** The draft offset of the `@` or `/` whose menu Back closed; typing elsewhere opens menus again. */
    val dismissedAt: Int? = null,
    /** Why the last pick was not attached, shown over the editor until the next edit. */
    val notice: String? = null,
)

/**
 * What the `+` sheet and the `@` and `/` menus offer. The wiring fills the session's [commands],
 * the host's [skills] and the [files] for the `@` query; [local] is the device's own state.
 */
@Immutable
data class ComposerAssist(
    /** The project the `@` menu searches, by name ("A file from troupe-web"). */
    val projectName: String? = null,
    /** False when there is no folder to search (a quick chat with no project). */
    val canMention: Boolean = false,
    val commands: List<AvailableCommand> = emptyList(),
    val skills: List<AgentSkill> = emptyList(),
    /** No chat session yet (new chat): the agent has listed no commands, so only skills show. */
    val beforeSession: Boolean = false,
    val files: FileSearch = FileSearch.Idle,
    val local: AssistLocal = AssistLocal(),
) {
    /** The sheet's Commands list for its search field. */
    val sheetItems: List<SlashItem> get() = slashItems(commands, skills, local.sheetQuery)

    /** The menu the caret opens in [draft], unless Back closed it. */
    fun inlineMenu(draft: ComposerDraft): InlineMenu? {
        val caret = draft.caret ?: return null
        if (canMention) {
            findMentionTrigger(draft.text, caret)?.let { trigger ->
                return if (trigger.start == local.dismissedAt) null else InlineMenu.Mention(trigger, searchFor(trigger.query))
            }
        }
        val slash = findSlashTrigger(draft.text, caret) ?: return null
        if (local.dismissedAt == 0) return null
        return InlineMenu.Slash(slash, slashItems(commands, skills, slash.filter))
    }

    /** The search state for [query]: an answer for an older query still reads as loading. */
    private fun searchFor(query: String): FileSearch = when {
        query.isEmpty() -> FileSearch.Idle
        files is FileSearch.Done && files.query == query -> files
        files is FileSearch.Failed && files.query == query -> files
        else -> FileSearch.Loading(query)
    }
}

/** The menu shown above the composer while the caret is in an `@` or a leading `/` word. */
@Immutable
sealed interface InlineMenu {
    @Immutable
    data class Mention(val trigger: MentionTrigger, val search: FileSearch) : InlineMenu

    @Immutable
    data class Slash(val trigger: SlashTrigger, val items: List<SlashItem>) : InlineMenu
}

/** The system pickers behind the sheet's tiles. */
enum class AttachSource(val label: String) {
    Photo("Photo"),
    Camera("Camera"),
    File("File"),
}

/** Events from the `+` sheet, the `@` and `/` menus and the attachment chips; all local. */
sealed interface AssistEvent {
    data class Attach(val attachment: PendingAttachment) : AssistEvent
    data class Refused(val message: String) : AssistEvent
    data class RemoveAttachment(val id: String) : AssistEvent
    data class PickFile(val mention: FileMention) : AssistEvent
    data class PickSlash(val item: SlashItem) : AssistEvent
    data class SheetQuery(val query: String) : AssistEvent

    /** "Mention a file": an `@` at the caret, so the `@` menu opens. */
    data object StartMention : AssistEvent

    /** Back over an open menu. */
    data object DismissMenu : AssistEvent

    /** The pick goes into the draft, so the sheet it came from closes. */
    val closesSheet: Boolean get() = this is PickSlash || this is StartMention
}

/** The draft and local state after [event]. */
data class AssistResult(val draft: ComposerDraft, val local: AssistLocal)

fun ComposerAssist.reduce(draft: ComposerDraft, event: AssistEvent): AssistResult = when (event) {
    is AssistEvent.Attach -> AssistResult(draft.copy(attachments = draft.attachments + event.attachment), local.copy(notice = null))
    is AssistEvent.Refused -> AssistResult(draft, local.copy(notice = event.message))
    is AssistEvent.RemoveAttachment ->
        AssistResult(draft.copy(attachments = draft.attachments.filterNot { it.id == event.id }), local.copy(notice = null))
    is AssistEvent.PickFile -> {
        val trigger = draft.caret?.let { findMentionTrigger(draft.text, it) }
        val edited = if (trigger != null) {
            applyMention(draft.text, trigger, event.mention.display).let { draft.withText(it.text, it.caret) }
        } else {
            draft.insert("@${event.mention.display} ")
        }
        val mentions = draft.mentions.filterNot { it.absPath == event.mention.absPath } + event.mention
        AssistResult(edited.copy(mentions = mentions), local.copy(dismissedAt = null))
    }
    is AssistEvent.PickSlash -> {
        val edit = applySlash(draft.text, event.item.name)
        val skills = when (val item = event.item) {
            is SlashItem.Skill -> draft.skills.filterNot { it.name == item.name } + SkillRef(item.name, item.path)
            is SlashItem.Command -> draft.skills
        }
        AssistResult(draft.withText(edit.text, edit.caret).copy(skills = skills), local.copy(dismissedAt = null, sheetQuery = ""))
    }
    is AssistEvent.SheetQuery -> AssistResult(draft, local.copy(sheetQuery = event.query))
    AssistEvent.StartMention -> {
        val at = draft.selectionStart.coerceIn(0, draft.text.length)
        val spaced = at > 0 && !draft.text[at - 1].isWhitespace()
        AssistResult(draft.insert(if (spaced) " @" else "@"), local.copy(dismissedAt = null))
    }
    AssistEvent.DismissMenu -> {
        val open = inlineMenu(draft)
        val at = when (open) {
            is InlineMenu.Mention -> open.trigger.start
            is InlineMenu.Slash -> 0
            null -> local.dismissedAt
        }
        AssistResult(draft, local.copy(dismissedAt = at))
    }
}

/**
 * A typed edit: a dismissed menu stays closed only while its trigger is still there, and the
 * attach refusal goes away.
 */
fun ComposerAssist.afterEdit(draft: ComposerDraft): AssistLocal {
    val dismissed = local.dismissedAt ?: return local.copy(notice = null)
    val stillThere = draft.text.getOrNull(dismissed).let { it == '@' || (dismissed == 0 && it == '/') }
    return local.copy(notice = null, dismissedAt = dismissed.takeIf { stillThere })
}
