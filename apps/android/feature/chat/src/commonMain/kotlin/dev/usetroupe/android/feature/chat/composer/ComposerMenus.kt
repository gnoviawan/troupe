package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.Image
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.TroupeTool
import dev.usetroupe.android.core.data.composer.matchedIndices
import dev.usetroupe.android.core.data.composer.sent
import dev.usetroupe.android.core.design.SystemBackHandler
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow
import dev.usetroupe.android.feature.chat.transcript.media.AttachmentCard
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaPlace
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.fileKind
import dev.usetroupe.android.feature.chat.transcript.media.mediaAddress
import dev.usetroupe.android.feature.chat.transcript.media.rememberMediaImage

private val MenuShape = RoundedCornerShape(16.dp)

/**
 * The `@` or `/` menu, a popover card just above the composer so the rows sit near the thumb
 * (chat v2 A2, A3). It scrolls past five rows; Back closes it until the word changes. A Model or
 * option row of the `/` menu sends its event to [onPicker].
 */
@Composable
internal fun InlineMenuPanel(
    menu: InlineMenu,
    assist: ComposerAssist,
    onAssist: (AssistEvent) -> Unit,
    onPicker: (ModelPickerEvent) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    SystemBackHandler { onAssist(AssistEvent.DismissMenu) }
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.menu, MenuShape, fill = colors.popover)
            .border(TroupeHairline.Thin, colors.border, MenuShape)
            .clip(MenuShape)
            .padding(bottom = 4.dp)
            .testTag(if (menu is InlineMenu.Mention) "mention-menu" else "slash-menu"),
    ) {
        when (menu) {
            is InlineMenu.Mention -> MentionMenu(menu, assist, onAssist)
            is InlineMenu.Slash -> SlashMenu(menu, assist, onAssist, onPicker)
        }
    }
}

private val MenuMaxHeight = 264.dp

@Composable
private fun MentionMenu(menu: InlineMenu.Mention, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    val search = menu.search
    LazyColumn(Modifier.heightIn(max = MenuMaxHeight)) {
        item(key = "heading:files") { MenuHeader("Files") }
        if (search is FileSearch.Done && search.files.isNotEmpty()) {
            itemsIndexed(search.files, key = { _, file -> file.absPath }) { index, file ->
                FileRow(file, query = search.query, highlighted = index == 0, onClick = { onAssist(AssistEvent.PickFile(file)) })
            }
        } else {
            item(key = "note") { FilesNote(search, assist, onAssist) }
        }
        if (menu.chats.isNotEmpty()) {
            item(key = "heading:chats") { MenuHeader("Chats") }
            items(menu.chats, key = { "chat:${it.id}" }) { chat ->
                MenuRow(
                    icon = TroupeIcons.Chat,
                    title = boldMatches(chat.title, menu.trigger.query),
                    hint = chat.place.ifEmpty { null },
                    highlighted = false,
                    description = "Mention the chat ${chat.title}",
                    onClick = { onAssist(AssistEvent.PickChat(chat)) },
                )
            }
        }
    }
}

/** What stands in place of the files of [search]: a hint, that it is still looking, or why there are none. */
@Composable
internal fun FilesNote(search: FileSearch, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    val where = assist.projectName ?: "this project"
    val note = Modifier.padding(horizontal = 16.dp, vertical = 14.dp)
    when (search) {
        FileSearch.Idle -> MenuNote("Type a file name to search $where", note)
        is FileSearch.Loading -> MenuNote("Searching $where…", note.semantics { contentDescription = "Searching files" }) { TroupeSpinner(size = 14.dp) }
        FileSearch.NoProject -> NoProjectNote(assist.canPickProject, onPick = { onAssist(AssistEvent.PickProject) })
        is FileSearch.Failed -> FailureNote(
            search.failure,
            failed = "Couldn't search files",
            tooOld = "Update Troupe on this computer to search files here",
            onRetry = { onAssist(AssistEvent.RetrySearch) },
            modifier = Modifier.testTag("mention-error"),
        )
        is FileSearch.Done -> MenuNote("No files match “${search.query}”", note)
    }
}

@Composable
private fun SlashMenu(menu: InlineMenu.Slash, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit, onPicker: (ModelPickerEvent) -> Unit) {
    if (menu.sections.isEmpty()) {
        slashEmptyText(assist, menu.trigger.filter)?.let { MenuNote(it, Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) }
        SkillsNote(assist, onAssist)
        return
    }
    val first = menu.rows.first().key
    val lastList = menu.sections.indexOfLast { it.rows.first() is SlashRow.Item }
    // Troupe's tools are always there, so on their own they are still an empty menu.
    val nothing = if (menu.trigger.filter.isBlank() && menu.sections.all { it.rows.first() is SlashRow.Tool }) slashEmptyText(assist, "") else null
    val onClick: (SlashRow) -> Unit = { row ->
        when (row) {
            is SlashRow.Item -> onAssist(AssistEvent.PickSlash(row.item, menu.trigger))
            is SlashRow.Tool -> onAssist(AssistEvent.PickTool(row.tool, menu.trigger))
            is SlashRow.Control -> {
                onAssist(AssistEvent.PickControl(menu.trigger))
                row.event?.let(onPicker)
            }
        }
    }
    // A new filter can put another section on top, and the list would stay with the row it showed.
    val scroll = rememberSaveable(menu.trigger.filter, saver = LazyListState.Saver) { LazyListState() }
    LazyColumn(Modifier.heightIn(max = MenuMaxHeight), state = scroll) {
        val note = { if (assist.skillsFailure != null) item(key = "skills-note") { SkillsNote(assist, onAssist) } }
        if (nothing != null) item(key = "nothing") { MenuNote(nothing, Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) }
        // A filter that only finds models or efforts was not looking for a skill.
        if (lastList < 0 && menu.trigger.filter.isBlank()) note()
        menu.sections.forEachIndexed { index, section ->
            slashSection(section, menu.trigger.filter, first, onClick)
            if (index == lastList) note()
        }
    }
}

private fun LazyListScope.slashSection(section: SlashSection, query: String, first: String, onClick: (SlashRow) -> Unit) {
    item(key = "heading:${section.heading}") { MenuHeader(section.heading) }
    items(section.rows, key = { it.key }) { row ->
        SlashMenuRow(row, query = query, highlighted = row.key == first, onClick = { onClick(row) })
    }
}

/** `GET /skills` failed: said in the menu, so an empty Skills list does not read as "none installed". */
@Composable
internal fun SkillsNote(assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    val failure = assist.skillsFailure ?: return
    FailureNote(
        failure,
        failed = "Couldn't load skills",
        tooOld = "Update Troupe on this computer to see skills here",
        onRetry = { onAssist(AssistEvent.RetrySkills) },
        modifier = Modifier.testTag("skills-error"),
    )
}

/** One muted line for a failed host read, with Retry when asking again can help. */
@Composable
private fun FailureNote(failure: AssistFailure, failed: String, tooOld: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    when (failure) {
        AssistFailure.HostTooOld -> MenuNote(tooOld, modifier.padding(horizontal = 16.dp, vertical = 14.dp))
        AssistFailure.Failed -> MenuNoteWithAction(failed, "Try again", onRetry, modifier)
    }
}

/** `@` in a chat with no project says so; before the chat starts it also offers a project. */
@Composable
private fun NoProjectNote(canPick: Boolean, onPick: () -> Unit) {
    val text = "No project folder to search"
    if (!canPick) {
        MenuNote(text, Modifier.padding(horizontal = 16.dp, vertical = 14.dp))
        return
    }
    MenuNoteWithAction(text, "Pick a project", onClick = onPick, Modifier.testTag("mention-no-project"))
}

@Composable
private fun MenuNoteWithAction(text: String, action: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        MenuNote(text, Modifier.weight(1f))
        ComposerButton(onClick = onClick, style = ComposerButtonStyle.Secondary, height = 36.dp, horizontalPadding = 12.dp) { ButtonLabel(action) }
    }
}

/** `PICKER_LABEL`: 12/16 muted over each group. */
@Composable
internal fun MenuHeader(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 12.sp, lineHeight = 16.sp),
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier.padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 4.dp).semantics { heading() },
    )
}

/** A file or folder hit: the name, matched letters bold, over its parent folder. */
@Composable
private fun FileRow(file: FileMention, query: String, highlighted: Boolean, onClick: () -> Unit) {
    val path = file.path.trimEnd('/')
    val name = path.substringAfterLast('/') + if (file.isFolder) "/" else ""
    val folder = path.substringBeforeLast('/', missingDelimiterValue = "")
    MenuRow(
        icon = if (file.isFolder) TroupeIcons.Folder else TroupeIcons.FileText,
        title = boldMatches(name, query),
        hint = folder.ifEmpty { null },
        highlighted = highlighted,
        description = "Mention ${file.path}",
        onClick = onClick,
    )
}

/** A skill (name), a command (`/name`), a tool or a Model or option value, over its one-line hint. */
@Composable
private fun SlashMenuRow(row: SlashRow, query: String, highlighted: Boolean, onClick: () -> Unit) {
    when (row) {
        is SlashRow.Item -> {
            val item = row.item
            val title = if (item is SlashItem.Command) "/${item.name}" else item.name
            MenuRow(
                icon = if (item is SlashItem.Command) TroupeIcons.TerminalSquare else TroupeIcons.Sparkles,
                title = boldMatches(title, query),
                hint = item.detail.ifBlank { null },
                highlighted = highlighted,
                description = "/${item.name}, ${item.detail}",
                onClick = onClick,
            )
        }
        is SlashRow.Tool -> MenuRow(
            icon = row.tool.icon,
            title = boldMatches(row.tool.label, query),
            hint = row.tool.description,
            highlighted = highlighted,
            description = "${row.tool.label}, ${row.tool.description}",
            onClick = onClick,
        )
        is SlashRow.Control -> MenuRow(
            icon = when (val icon = row.icon) {
                ControlIcon.Model -> TroupeIcons.Cpu
                ControlIcon.Option -> TroupeIcons.Brain
                is ControlIcon.Mode -> modeIcon(null, icon.modeId)
            },
            title = boldMatches(row.label, query),
            hint = row.hint?.ifBlank { null },
            highlighted = highlighted || row.selected,
            description = listOfNotNull(row.label, row.hint, "current".takeIf { row.selected }).joinToString(", "),
            onClick = onClick,
        )
    }
}

internal val TroupeTool.icon: ImageVector get() = when (id) {
    "browser" -> TroupeIcons.Globe
    "canvas" -> TroupeIcons.Canvas
    "comu" -> TroupeIcons.Monitor
    "automations" -> TroupeIcons.CalendarClock
    else -> TroupeIcons.Bot
}

private val RowShape = RoundedCornerShape(10.dp)

/**
 * A two-line menu row (`mode-menu.tsx`): a 16dp glyph lane, the title over a muted hint. The
 * picked row has the `foreground`/10 fill and no tick (docs/design menus.md).
 */
@Composable
private fun MenuRow(
    icon: ImageVector,
    title: AnnotatedString,
    hint: String?,
    highlighted: Boolean,
    description: String,
    onClick: () -> Unit,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .padding(horizontal = 4.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(RowShape)
            .background(if (highlighted) colors.foreground.copy(alpha = 0.1f) else Color.Transparent)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = description }
            .padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.row.copy(fontSize = 15.sp, lineHeight = 20.sp), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (hint != null) {
                Text(hint, style = TroupeTheme.typography.caption.copy(fontSize = 12.sp, lineHeight = 16.sp), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** [text] with the letters [query] matched in semibold (`matchedIndices`). */
@Composable
private fun boldMatches(text: String, query: String): AnnotatedString {
    val bold = remember(text, query) { matchedIndices(text, query).toSet() }
    return remember(text, bold) {
        buildAnnotatedString {
            text.forEachIndexed { i, c ->
                if (i in bold) withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(c) } else append(c)
            }
        }
    }
}

/** A photo, and the height of a file beside it. */
private val FileSide = 52.dp

/**
 * The picked photos and files over the draft: a thumbnail for each photo and a name chip for each file, each with a remove button. A
 * tap opens it as the sent message will. Each of [adding] has the place it will stand in.
 */
@Composable
internal fun AttachmentStrip(attachments: List<PendingAttachment>, adding: List<String>, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(start = 20.dp, end = 14.dp).testTag("composer-attachments")) {
        attachments.forEach { attachment ->
            androidx.compose.runtime.key(attachment.id) {
                AttachmentChip(
                    attachment,
                    enabled = enabled,
                    onOpen = { onAssist(AssistEvent.OpenAttachment(attachment.id)) },
                    onRemove = { onAssist(AssistEvent.RemoveAttachment(attachment.id)) },
                )
            }
        }
        adding.forEach { pick ->
            androidx.compose.runtime.key(pick) {
                Removable("Stop adding", enabled, onRemove = { onAssist(AssistEvent.StopAdding(pick)) }) { ComingChip() }
            }
        }
    }
}

/** Why the last pick was not attached, under the strip. */
@Composable
internal fun AttachmentRefusal(words: String, alone: Boolean) {
    Text(
        words,
        style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp),
        color = TroupeTheme.colors.destructive,
        modifier = Modifier.padding(start = 20.dp, top = if (alone) 12.dp else 6.dp, end = 14.dp).testTag("composer-attach-notice"),
    )
}

@Composable
private fun AttachmentChip(attachment: PendingAttachment, enabled: Boolean, onOpen: () -> Unit, onRemove: () -> Unit) =
    Removable("Remove ${attachment.name}", enabled, onRemove) {
        when (val sent = remember(attachment) { attachment.sent() }) {
            is SentAttachment.Image -> PhotoChip(attachment.name, sent.media.address?.let { mediaAddress(it, LocalMediaPlace.current) } ?: sent.media.url, onOpen)
            is SentAttachment.TextFile, is SentAttachment.Video -> FileChip(attachment.name, detailOf(attachment), onOpen)
            is SentAttachment.Audio, is SentAttachment.File -> FileChip(attachment.name, detailOf(attachment), onOpen = null)
        }
    }

@Composable
private fun Removable(label: String, enabled: Boolean, onRemove: () -> Unit, chip: @Composable () -> Unit) {
    // Remove is on the corner. Its target goes out to the next file and not to the middle of this one, where a tap opens it.
    Box {
        Box(Modifier.padding(top = 12.dp, end = 20.dp)) { chip() }
        val press = remember { MutableInteractionSource() }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .size(44.dp)
                .clickable(press, indication = null, enabled = enabled, role = Role.Button, onClick = onRemove)
                .semantics { contentDescription = label }
                .testTag("composer-attachment-remove"),
        ) {
            val colors = TroupeTheme.colors
            Box(
                Modifier.padding(start = 10.dp, top = 6.dp).size(20.dp).clip(CircleShape).background(colors.foreground).indication(press, LocalIndication.current),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.X, contentDescription = null, tint = colors.background, modifier = Modifier.size(12.dp))
            }
        }
    }
}

/** The place of a file that is still coming, as large as a photo. */
@Composable
private fun ComingChip() {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(FileSide)
            .clip(TroupeRadii.ButtonShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, TroupeRadii.ButtonShape)
            .semantics { contentDescription = "Adding…" }
            .testTag("composer-adding"),
        contentAlignment = Alignment.Center,
    ) {
        TroupeSpinner(size = 20.dp)
    }
}

@Composable
private fun PhotoChip(name: String, url: String, onOpen: () -> Unit) {
    val colors = TroupeTheme.colors
    val image = rememberMediaImage(url, CHIP_IMAGE_PX)
    Box(
        Modifier
            .size(FileSide)
            .clip(TroupeRadii.ButtonShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, TroupeRadii.ButtonShape)
            .clickable(role = Role.Image, onClickLabel = "Open image", onClick = onOpen)
            .semantics { contentDescription = "Photo $name" },
        contentAlignment = Alignment.Center,
    ) {
        if (image is MediaImageState.Ready) {
            Image(image.bitmap, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(FileSide))
        } else {
            Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        }
    }
}

@Composable
private fun FileChip(name: String, detail: String, onOpen: (() -> Unit)?) = AttachmentCard(
    icon = TroupeIcons.FileText,
    name = name,
    detail = detail,
    description = "File $name",
    least = FileSide,
    modifier = Modifier
        .widthIn(max = 200.dp)
        .then(if (onOpen == null) Modifier else Modifier.clickable(role = Role.Button, onClickLabel = "Open file", onClick = onOpen)),
)

private fun detailOf(attachment: PendingAttachment): String =
    if (attachment is PendingAttachment.TextFile) sizeLabel(attachment.text.encodeToByteArray().size) else fileKind(attachment.name, attachment.mimeType)

/** A chip's size line (chat v2 A5 "212 KB"): bytes under 1 KB, else whole KB. */
internal fun sizeLabel(bytes: Int): String = if (bytes < 1024) "$bytes B" else "${(bytes + 512) / 1024} KB"

/** The long edge a chip asks for: its square stays sharp on a 3x screen with a 2:1 photo. */
private const val CHIP_IMAGE_PX = 336

/** What an empty `/` menu says; null when [SkillsNote] already says all there is to say. */
internal fun slashEmptyText(assist: ComposerAssist, filter: String): String? = when {
    filter.isNotBlank() -> "No commands or skills match “$filter”"
    assist.beforeSession && assist.skillsFailure != null -> null
    assist.beforeSession -> "No skills on this computer. The agent's commands show once the chat starts."
    else -> "This agent has not listed any commands yet."
}

internal val SlashItem.key: String get() = when (this) {
    is SlashItem.Command -> "command:$name"
    is SlashItem.Skill -> "skill:$name"
}

/** The row's second line: a skill says that it is one. */
internal val SlashItem.detail: String get() = when (this) {
    is SlashItem.Command -> description
    is SlashItem.Skill -> if (description.isBlank()) "Skill" else "Skill · $description"
}

/** A muted one-line note in a menu: empty, loading or failed. */
@Composable
internal fun MenuNote(text: String, modifier: Modifier = Modifier, leading: @Composable (() -> Unit)? = null) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        leading?.invoke()
        Text(text, style = TroupeTheme.typography.row.copy(fontSize = 14.sp), color = TroupeTheme.colors.mutedForeground)
    }
}
