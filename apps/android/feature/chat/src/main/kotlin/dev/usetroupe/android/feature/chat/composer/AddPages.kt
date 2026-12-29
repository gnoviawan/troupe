package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.TROUPE_TOOLS
import dev.usetroupe.android.core.design.LocalRowEnd
import dev.usetroupe.android.core.design.LocalTextEdge
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.SectionLabel
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField

/** A page shows this many rows of one kind; past it the search finds the others. */
private const val MOST_ROWS = 40

/** The search field of [page], which stands over its list. */
@Composable
internal fun AddPageSearch(page: AddPage?, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    val query = assist.local.sheetQuery
    when (page) {
        AddPage.Mention -> PageSearch(query, "Search ${if (assist.canMention) assist.projectName ?: "this project" else "chats"}", onAssist, busy = assist.sheetFiles is FileSearch.Loading)
        AddPage.Skills -> if (assist.itemCount > SEARCH_FROM) PageSearch(query, "Search skills and commands", onAssist)
        AddPage.Connectors, AddPage.Tools, null -> Unit
    }
}

/** The files the project changed and the other chats; a search looks in all of its files. */
@Composable
internal fun MentionPage(assist: ComposerAssist, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    val now = assist.sheetFiles
    val searching = now is FileSearch.Loading
    // Each letter is a new search. The files the last one found stay until the next has its answer; the
    // search field says that it is on its way. The phone knows the chats, so they follow every letter.
    val files = remember { mutableStateOf(now) }.apply { if (!searching) value = now }.value
    val query = assist.local.sheetQuery
    val chats = assist.sheetChats
    when (files) {
        FileSearch.NoProject ->
            if (assist.canPickProject) NoteWithAction("No project folder to search", "Pick a project") { onAssist(AssistEvent.PickProject) }
        FileSearch.Idle -> {
            FileRows("Changed", assist.sheetChanged, enabled, onAssist)
            if (!searching && assist.changed.isEmpty() && chats.isEmpty()) RowNote("Type a name to find a file.")
        }
        is FileSearch.Loading -> RowNote("Searching…")
        is FileSearch.Failed -> when (files.failure) {
            AssistFailure.HostTooOld -> RowNote("Update Troupe on this computer to search files here")
            AssistFailure.Failed -> NoteWithAction("Couldn't search files", "Try again", enabled = !searching) { onAssist(AssistEvent.RetrySearch) }
        }
        is FileSearch.Done -> {
            FileRows("Files", files.files, enabled, onAssist)
            if (files.files.isEmpty()) RowNote("No files match “${files.query}”")
        }
    }
    if (chats.isEmpty()) {
        if (!assist.canMention) RowNote(if (query.isBlank()) "No other chats yet." else "No chats match “$query”")
        return
    }
    SectionLabel("Chats", top = 14.dp)
    chats.take(MOST_ROWS).forEach { chat ->
        key(chat.id) {
            SheetRow(
                title = chat.title,
                subtitle = chat.place,
                icon = TroupeIcons.Chat,
                enabled = enabled,
                onClick = { onAssist(AssistEvent.PickChat(chat)) },
                modifier = Modifier.testTag("mention-chat"),
            )
        }
    }
    MoreNote(chats.size)
}

@Composable
private fun FileRows(label: String, files: List<FileMention>, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    if (files.isEmpty()) return
    SectionLabel(label, top = 14.dp)
    files.take(MOST_ROWS).forEach { file ->
        key(file.absPath) {
            val path = file.path.trimEnd('/')
            SheetRow(
                title = path.substringAfterLast('/'),
                subtitle = path.substringBeforeLast('/', "").ifEmpty { null },
                icon = if (file.isFolder) TroupeIcons.Folder else TroupeIcons.FileCode,
                enabled = enabled,
                onClick = { onAssist(AssistEvent.PickFile(file)) },
                modifier = Modifier.testTag("mention-file"),
            )
        }
    }
    MoreNote(files.size)
}

/** The list that a typed `/` opens, without the chat's model and options. */
@Composable
internal fun SkillsPage(assist: ComposerAssist, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    val query = assist.local.sheetQuery
    val sections = assist.sheetSections
    if (sections.isEmpty()) slashEmptyText(assist, query)?.let { RowNote(it) }
    sections.forEach { section ->
        SectionLabel(section.heading, top = 14.dp)
        val rows = section.rows.filterIsInstance<SlashRow.Item>()
        rows.take(MOST_ROWS).forEach { row ->
            key(row.key) {
                val item = row.item
                SheetRow(
                    title = if (item is SlashItem.Command) "/${item.name}" else item.name,
                    subtitle = item.description.ifBlank { null },
                    icon = if (item is SlashItem.Command) TroupeIcons.TerminalSquare else TroupeIcons.Sparkles,
                    enabled = enabled,
                    onClick = { onAssist(AssistEvent.PickSlash(item, null)) },
                )
            }
        }
        MoreNote(rows.size)
    }
    when (assist.skillsFailure) {
        null -> Unit
        AssistFailure.HostTooOld -> RowNote("Update Troupe on this computer to see skills here", Modifier.testTag("skills-error"))
        AssistFailure.Failed -> NoteWithAction("Couldn't load skills", "Try again", Modifier.testTag("skills-error")) { onAssist(AssistEvent.RetrySkills) }
    }
}

/** Fewer rows than this fit on the screen, so they need no search. */
private const val SEARCH_FROM = 12

/** The desktop's five. A tap puts the tool in the message as a pill. */
@Composable
internal fun ToolsPage(enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    TROUPE_TOOLS.forEach { tool ->
        SheetRow(
            title = tool.label,
            subtitle = tool.description,
            icon = tool.icon,
            enabled = enabled,
            onClick = { onAssist(AssistEvent.PickTool(tool, null)) },
            modifier = Modifier.testTag("tool-${tool.id}"),
        )
    }
    RowNote("For the next message only.")
}

@Composable
private fun PageSearch(query: String, placeholder: String, onAssist: (AssistEvent) -> Unit, busy: Boolean = false) = SheetSearchField(
    value = query,
    onValueChange = { onAssist(AssistEvent.SheetQuery(it)) },
    placeholder = placeholder,
    label = placeholder,
    modifier = Modifier.padding(start = LocalTextEdge.current, end = LocalTextEdge.current, bottom = 8.dp).testTag("attach-search"),
    busy = busy,
)

/** Said when a list is cut, so nobody reads it as the whole one. */
@Composable
private fun MoreNote(all: Int) {
    if (all > MOST_ROWS) RowNote("$MOST_ROWS of $all. Search to find the others.")
}

@Composable
private fun NoteWithAction(text: String, action: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    Row(modifier.fillMaxWidth().padding(end = LocalRowEnd.current), verticalAlignment = Alignment.CenterVertically) {
        RowNote(text, Modifier.weight(1f))
        TroupeButton(action, onClick, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.PhoneSmall, enabled = enabled)
    }
}
