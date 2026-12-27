package dev.usetroupe.android.feature.chat.composer

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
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
import dev.usetroupe.android.core.data.composer.SlashItem
import dev.usetroupe.android.core.data.composer.matchedIndices
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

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
    BackHandler { onAssist(AssistEvent.DismissMenu) }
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
    val where = assist.projectName ?: "this project"
    MenuHeader("Files")
    val note = Modifier.padding(horizontal = 16.dp, vertical = 14.dp)
    when (val search = menu.search) {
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
        is FileSearch.Done -> if (search.files.isEmpty()) {
            MenuNote("No files match “${search.query}”", note)
        } else {
            LazyColumn(Modifier.heightIn(max = MenuMaxHeight)) {
                itemsIndexed(search.files, key = { _, file -> file.absPath }) { index, file ->
                    FileRow(file, query = search.query, highlighted = index == 0, onClick = { onAssist(AssistEvent.PickFile(file)) })
                }
            }
        }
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
    val onClick: (SlashRow) -> Unit = { row ->
        when (row) {
            is SlashRow.Item -> onAssist(AssistEvent.PickSlash(row.item, menu.trigger))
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
        AssistFailure.Failed -> MenuNoteWithAction(failed, "Retry", onRetry, modifier)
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

/** A skill (name), a command (`/name`) or a Model or option value, over its one-line hint. */
@Composable
internal fun SlashMenuRow(row: SlashRow, query: String, highlighted: Boolean, onClick: () -> Unit, enabled: Boolean = true) {
    when (row) {
        is SlashRow.Item -> {
            val item = row.item
            val title = if (item is SlashItem.Command) "/${item.name}" else item.name
            MenuRow(
                icon = if (item is SlashItem.Command) TroupeIcons.TerminalSquare else TroupeIcons.Sparkles,
                title = boldMatches(title, query),
                hint = item.detail.ifBlank { null },
                highlighted = highlighted,
                enabled = enabled,
                description = "/${item.name}, ${item.detail}",
                onClick = onClick,
            )
        }
        is SlashRow.Control -> MenuRow(
            icon = when (val icon = row.icon) {
                ControlIcon.Model -> TroupeIcons.Cpu
                ControlIcon.Option -> TroupeIcons.Brain
                is ControlIcon.Mode -> modeIcon(icon.modeId)
            },
            title = boldMatches(row.label, query),
            hint = row.hint?.ifBlank { null },
            highlighted = highlighted || row.selected,
            enabled = enabled,
            description = listOfNotNull(row.label, row.hint, "current".takeIf { row.selected }).joinToString(", "),
            onClick = onClick,
        )
    }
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
    enabled: Boolean = true,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .padding(horizontal = 4.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(RowShape)
            .background(if (highlighted) colors.foreground.copy(alpha = 0.1f) else Color.Transparent)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .alpha(if (enabled) 1f else 0.5f)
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

private val ChipShape = RoundedCornerShape(12.dp)

/**
 * The picked photos and files above the editor (`AttachmentPreviewGroup.tsx`): a 56dp thumbnail
 * per photo and a name chip per file, each with a remove button, then the refusal of the last pick.
 */
@Composable
internal fun AttachmentStrip(attachments: List<PendingAttachment>, notice: String?, enabled: Boolean, onAssist: (AssistEvent) -> Unit) {
    if (attachments.isEmpty() && notice == null) return
    Column(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, top = 0.dp)) {
        if (attachments.isNotEmpty()) {
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).testTag("composer-attachments"),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                attachments.forEach { attachment ->
                    androidx.compose.runtime.key(attachment.id) {
                        AttachmentChip(attachment, enabled = enabled, onRemove = { onAssist(AssistEvent.RemoveAttachment(attachment.id)) })
                    }
                }
            }
        }
        if (notice != null) {
            Text(
                notice,
                style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp),
                color = TroupeTheme.colors.destructive,
                modifier = Modifier.padding(top = if (attachments.isEmpty()) 12.dp else 6.dp, start = 4.dp).testTag("composer-attach-notice"),
            )
        }
    }
}

@Composable
private fun AttachmentChip(attachment: PendingAttachment, enabled: Boolean, onRemove: () -> Unit) {
    // The chip sits 16dp in from the top and end so the remove button's 48dp target fits round its corner.
    Box {
        Box(Modifier.padding(top = 16.dp, end = 16.dp)) {
            when (attachment) {
                is PendingAttachment.Image -> PhotoChip(attachment)
                is PendingAttachment.TextFile -> FileChip(attachment)
            }
        }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .size(48.dp)
                .clickable(enabled = enabled, role = Role.Button, onClick = onRemove)
                .semantics { contentDescription = "Remove ${attachment.name}" }
                .testTag("composer-attachment-remove"),
            contentAlignment = Alignment.Center,
        ) {
            val colors = TroupeTheme.colors
            Box(Modifier.size(20.dp).background(colors.foreground, CircleShape), contentAlignment = Alignment.Center) {
                Icon(TroupeIcons.X, contentDescription = null, tint = colors.background, modifier = Modifier.size(12.dp))
            }
        }
    }
}

@Composable
private fun PhotoChip(attachment: PendingAttachment.Image) {
    val colors = TroupeTheme.colors
    val thumb = remember(attachment.id) { thumbnail(attachment.data) }
    Box(
        Modifier
            .size(56.dp)
            .clip(ChipShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, ChipShape)
            .semantics { contentDescription = "Photo ${attachment.name}" },
        contentAlignment = Alignment.Center,
    ) {
        if (thumb != null) {
            Image(thumb, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(56.dp))
        } else {
            Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(20.dp))
        }
    }
}

@Composable
private fun FileChip(attachment: PendingAttachment.TextFile) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .heightIn(min = 56.dp)
            .widthIn(max = 200.dp)
            .clip(ChipShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, ChipShape)
            .padding(start = 12.dp, end = 18.dp)
            .semantics(mergeDescendants = true) { contentDescription = "File ${attachment.name}" },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.FileText, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f, fill = false)) {
            Text(attachment.name, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(sizeLabel(attachment.text.encodeToByteArray().size), style = TroupeTheme.typography.caption.copy(fontSize = 11.sp, lineHeight = 14.sp), color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/** A chip's size line (chat v2 A5 "212 KB"): bytes under 1 KB, else whole KB. */
internal fun sizeLabel(bytes: Int): String = if (bytes < 1024) "$bytes B" else "${(bytes + 512) / 1024} KB"

private const val THUMB_PX = 168

/** A small bitmap of the photo for its chip; null when the bytes do not decode. */
private fun thumbnail(base64: String): ImageBitmap? = runCatching {
    val bytes = Base64.decode(base64, Base64.DEFAULT)
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (bounds.outWidth / (sample * 2) >= THUMB_PX && bounds.outHeight / (sample * 2) >= THUMB_PX) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample; inPreferredConfig = Bitmap.Config.ARGB_8888 }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}.getOrNull()
