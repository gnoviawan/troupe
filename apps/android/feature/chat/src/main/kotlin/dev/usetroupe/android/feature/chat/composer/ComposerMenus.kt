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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.troupeShadow

private val MenuShape = RoundedCornerShape(16.dp)

/**
 * The `@` or `/` menu, a popover card just above the composer so the rows sit near the thumb
 * (mockup `c-attach` notes). It scrolls past five rows; Back closes it until the word changes.
 */
@Composable
internal fun InlineMenuPanel(menu: InlineMenu, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    BackHandler { onAssist(AssistEvent.DismissMenu) }
    Column(
        modifier
            .fillMaxWidth()
            .troupeShadow(TroupeTheme.shadows.menu, MenuShape, fill = colors.popover)
            .border(TroupeHairline.Thin, colors.border, MenuShape)
            .clip(MenuShape)
            .testTag(if (menu is InlineMenu.Mention) "mention-menu" else "slash-menu"),
    ) {
        when (menu) {
            is InlineMenu.Mention -> MentionMenu(menu, assist, onAssist)
            is InlineMenu.Slash -> SlashMenu(menu, assist, onAssist)
        }
    }
}

private val MenuMaxHeight = 264.dp

@Composable
private fun MentionMenu(menu: InlineMenu.Mention, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    val where = assist.projectName ?: "this project"
    MenuHeader("Files in $where")
    val note = Modifier.padding(horizontal = 16.dp, vertical = 14.dp)
    when (val search = menu.search) {
        FileSearch.Idle -> MenuNote("Type a file name to search $where", note)
        is FileSearch.Loading -> MenuNote("Searching $where…", note.semantics { contentDescription = "Searching files" }) { TroupeSpinner(size = 14.dp) }
        is FileSearch.Failed -> MenuNote("Couldn't search files. ${search.message}", note)
        is FileSearch.Done -> if (search.files.isEmpty()) {
            MenuNote("No files match “${search.query}”", note)
        } else {
            LazyColumn(Modifier.heightIn(max = MenuMaxHeight)) {
                items(search.files, key = { it.absPath }) { file ->
                    FileRow(file, onClick = { onAssist(AssistEvent.PickFile(file)) })
                }
            }
        }
    }
}

@Composable
private fun SlashMenu(menu: InlineMenu.Slash, assist: ComposerAssist, onAssist: (AssistEvent) -> Unit) {
    MenuHeader(if (assist.beforeSession) "Skills" else "Commands and skills")
    if (menu.items.isEmpty()) {
        MenuNote(slashEmptyText(assist, menu.trigger.filter), Modifier.padding(horizontal = 16.dp, vertical = 14.dp))
        return
    }
    LazyColumn(Modifier.heightIn(max = MenuMaxHeight)) {
        items(menu.items, key = { it.key }) { item ->
            SlashRow(item, enabled = true, onClick = { onAssist(AssistEvent.PickSlash(item)) }, inset = 16.dp)
        }
    }
}

@Composable
private fun MenuHeader(text: String) {
    Text(
        text,
        style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp),
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 2.dp),
    )
}

/** A file hit: the name over its folder, both one line. */
@Composable
private fun FileRow(file: FileMention, onClick: () -> Unit) {
    val colors = TroupeTheme.colors
    val name = file.display.substringAfterLast('/')
    val folder = file.display.substringBeforeLast('/', missingDelimiterValue = "")
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Mention ${file.display}" }
            .padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(TroupeIcons.File, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f)) {
            Text(name, style = TroupeTheme.typography.row.copy(fontSize = 15.sp), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (folder.isNotEmpty()) {
                Text(folder, style = TroupeTheme.typography.caption.copy(fontSize = 12.sp, lineHeight = 16.sp), color = colors.mutedForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
        Text(attachment.name, style = TroupeTheme.typography.row.copy(fontSize = 13.sp), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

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
