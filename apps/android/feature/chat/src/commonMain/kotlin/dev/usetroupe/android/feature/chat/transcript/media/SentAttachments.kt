package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SentMedia
import dev.usetroupe.android.core.data.composer.fileExtension
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.rememberMenuMotion
import dev.usetroupe.android.core.design.sheet.OverPage
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalMarkdownActions

/** What a tap on an attachment opens, in a sent message and in the composer. */
@Immutable
internal sealed interface AttachmentPreview {
    /** The lightbox on [items] at [index]. */
    data class Media(val items: List<ReplyMediaItem>, val index: Int) : AttachmentPreview

    data class Text(val file: SentAttachment.TextFile) : AttachmentPreview
}

/** The preview of `attachments[index]`: a picture opens among the message's others. Null when there is nothing to open. */
internal fun previewOf(attachments: List<SentAttachment>, index: Int): AttachmentPreview? {
    val picked = attachments.getOrNull(index) ?: return null
    if (picked is SentAttachment.TextFile) return AttachmentPreview.Text(picked)
    if (picked.mediaItem() == null) return null
    val before = attachments.subList(0, index).count { it.isVisual }
    return AttachmentPreview.Media(attachments.filter { it.isVisual }.mapNotNull { it.mediaItem() }, before)
}

/** The same attachments, a picture or video on the computer's disk by the address a loader takes, or as a file where none leads there. */
internal fun List<SentAttachment>.at(place: MediaPlace?): List<SentAttachment> = map { attachment ->
    when (attachment) {
        is SentAttachment.Image -> attachment.media.at(place)?.let { attachment.copy(media = it) } ?: SentAttachment.File(attachment.name, "image/*")
        is SentAttachment.Video -> attachment.media.at(place)?.let { attachment.copy(media = it) } ?: SentAttachment.File(attachment.name, "video/*")
        is SentAttachment.Audio, is SentAttachment.File, is SentAttachment.TextFile -> attachment
    }
}

private fun SentMedia.at(place: MediaPlace?): SentMedia? {
    val written = address ?: return this
    return mediaAddress(written, place).ifEmpty { null }?.let { if (it == written) this else SentMedia.url(it) }
}

private val SentAttachment.isVisual: Boolean get() = this is SentAttachment.Image || this is SentAttachment.Video

private fun SentAttachment.mediaItem(): ReplyMediaItem? = when (this) {
    is SentAttachment.Image -> ReplyMediaItem(ReplyMediaKind.Image, media.url, name)
    is SentAttachment.Video -> ReplyMediaItem(ReplyMediaKind.Video, media.url, name)
    is SentAttachment.Audio, is SentAttachment.File, is SentAttachment.TextFile -> null
}

/**
 * Draws [preview] over the page. Save and Share show only where
 * [onSave] and [onShare] are given: a photo that is not sent yet is already on the phone.
 */
@Composable
internal fun AttachmentPreviewHost(
    preview: AttachmentPreview?,
    onDismiss: () -> Unit,
    onSave: ((ReplyMediaItem) -> Unit)? = null,
    onShare: ((ReplyMediaItem) -> Unit)? = null,
) {
    SheetHost(preview as? AttachmentPreview.Media) { media ->
        val motion = rememberMenuMotion(visible = true)
        OverPage { MediaLightbox(media.items, media.index, onDismiss, onSave, onShare, motion) }
    }
    SheetHost(preview as? AttachmentPreview.Text) { shown ->
        TroupeMobileSheet(visible = true, onDismissRequest = onDismiss, title = shown.file.name) {
            SelectionContainer(Modifier.padding(horizontal = 4.dp)) {
                Text(shown.file.text, style = TroupeTheme.typography.code, color = TroupeTheme.colors.foreground)
            }
        }
    }
}

private val TileSize = 96.dp
private val LoneWidth = 240.dp

/** The long edge a small tile asks for: a 2:1 photo cropped to 96dp stays sharp on a 3x screen. */
private const val SMALL_TILE_PX = 576
private val TileShape = RoundedCornerShape(16.dp)
private val CardShape = RoundedCornerShape(12.dp)

/**
 * A sent message's attachments, above its bubble on the same side (`MediaBlocks`,
 * `ChatMessage.tsx`): pictures as 96dp tiles, or one on its own at its own shape, then clips and
 * files as cards.
 */
@Composable
internal fun SentAttachments(
    sent: List<SentAttachment>,
    onOpen: (AttachmentPreview) -> Unit,
    onLongPress: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val place = LocalMediaPlace.current
    val attachments = remember(sent, place) { sent.at(place) }
    val open = { index: Int -> previewOf(attachments, index)?.let(onOpen); Unit }
    val visuals = remember(attachments) { attachments.withIndex().filter { it.value.isVisual } }
    Column(modifier, horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when (visuals.size) {
            0 -> Unit
            1 -> visuals.single().let { (index, visual) -> VisualTile(visual, lone = true, place = null, onClick = { open(index) }, onLongPress) }
            else -> FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                visuals.forEachIndexed { at, (index, visual) ->
                    VisualTile(visual, lone = false, place = "${at + 1} of ${visuals.size}", onClick = { open(index) }, onLongPress)
                }
            }
        }
        attachments.forEachIndexed { index, attachment ->
            when (attachment) {
                is SentAttachment.Image, is SentAttachment.Video -> Unit
                is SentAttachment.Audio -> AudioRow(ReplyMediaItem(ReplyMediaKind.Audio, attachment.media.url, attachment.name))
                is SentAttachment.File -> FileCard(attachment.name, attachment.mimeType, onClick = null, onLongPress = null)
                is SentAttachment.TextFile -> FileCard(attachment.name, "text/plain", onClick = { open(index) }, onLongPress = onLongPress)
            }
        }
    }
}

/**
 * What an agent sent beside its words, or what a step gave back: pictures and clips as those of a
 * reply, then files as cards. A tap on embedded text goes to [onText].
 */
@Composable
internal fun ReplyAttachments(sent: List<SentAttachment>, modifier: Modifier = Modifier, onText: ((SentAttachment.TextFile) -> Unit)? = null) {
    val place = LocalMediaPlace.current
    val actions = LocalMarkdownActions.current
    val attachments = remember(sent, place) { sent.at(place) }
    val media = remember(attachments) {
        attachments.mapNotNull { if (it is SentAttachment.Audio) ReplyMediaItem(ReplyMediaKind.Audio, it.media.url, it.name) else it.mediaItem() }
    }
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (media.isNotEmpty()) ReplyMediaBlock(media, onOpen = { index -> actions.onMedia(lightboxItems(media), index) })
        attachments.forEach { attachment ->
            when (attachment) {
                is SentAttachment.File -> FileCard(attachment.name, attachment.mimeType, onClick = null, onLongPress = null)
                is SentAttachment.TextFile -> FileCard(attachment.name, "text/plain", onClick = onText?.let { { it(attachment) } }, onLongPress = null)
                is SentAttachment.Image, is SentAttachment.Video, is SentAttachment.Audio -> Unit
            }
        }
    }
}

/** A picture or a video's first frame. One that cannot be read is the file card, so there is never an empty hole. */
@Composable
private fun VisualTile(attachment: SentAttachment, lone: Boolean, place: String?, onClick: () -> Unit, onLongPress: (() -> Unit)?) {
    val item = remember(attachment) { attachment.mediaItem() } ?: return
    val video = item.kind == ReplyMediaKind.Video
    val image = if (video) null else rememberMediaImage(item.url, if (lone) TILE_IMAGE_PX else SMALL_TILE_PX)
    val clip = if (video) rememberVideoInfo(item.url) else null
    val bitmap = clip?.poster ?: (image as? MediaImageState.Ready)?.bitmap
    val failure = clip?.failure ?: (image as? MediaImageState.Failed)?.why
    val away = failure == MediaFailure.Away
    if (image is MediaImageState.Failed && !away) {
        val why = mediaFailureText("It", image.why).takeIf { image.opens }
        return FileCard(attachment.name, "image/*", onClick = onClick.takeIf { image.opens }, onLongPress.takeIf { image.opens }, why)
    }
    val label = if (away) mediaFailureText(attachment.name, MediaFailure.Away, plays = video) else if (video) "Video: ${attachment.name}" else attachment.name
    Box(
        (if (lone) Modifier.widthIn(max = LoneWidth).fillMaxWidth().aspectRatio(rememberAspect(item.url, bitmap)) else Modifier.size(TileSize))
            .clip(TileShape)
            .background(TroupeTheme.colors.muted)
            .opens(if (video) "Open video" else "Open image", Role.Image, onClick, onLongPress)
            .semantics { contentDescription = listOfNotNull(label, place).joinToString(", ") },
        contentAlignment = Alignment.Center,
    ) {
        when {
            bitmap != null -> Image(bitmap, contentDescription = null, modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            away && lone -> MediaFailedWords(attachment.name, MediaFailure.Away, plays = video)
            away -> AwayGlyph()
            !video -> Icon(TroupeIcons.ImageIcon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(20.dp))
        }
        if (video && !away) PlayDisc()
    }
}

/** A tap opens it. A tappable child keeps the message's own long press from its gesture, so it hands it on. */
private fun Modifier.opens(label: String, role: Role, onClick: () -> Unit, onLongPress: (() -> Unit)?): Modifier = combinedClickable(
    role = role,
    onClickLabel = label,
    onLongClick = onLongPress,
    onLongClickLabel = onLongPress?.let { "Open Message actions" },
    onClick = onClick,
)

/** The lone tile's shape. It is kept with the row, so a picture scrolled back to does not grow into place. */
@Composable
private fun rememberAspect(url: String, bitmap: ImageBitmap?): Float {
    val seen = LocalMediaLoader.current.ratio(url)
    var kept by rememberSaveable { mutableFloatStateOf(seen?.let(::keptAspect) ?: DEFAULT_IMAGE_ASPECT) }
    val aspect = if (bitmap == null) kept else singleImageAspect(bitmap.width, bitmap.height)
    LaunchedEffect(aspect) { kept = aspect }
    return aspect
}

/** A file by name and kind, or [why] it is not shown; a tap opens its text where [onClick] is set. */
@Composable
private fun FileCard(name: String, mimeType: String?, onClick: (() -> Unit)?, onLongPress: (() -> Unit)?, why: String? = null) {
    val kind = why ?: fileKind(name, mimeType)
    AttachmentCard(
        icon = fileGlyph(mimeType),
        name = name,
        detail = kind,
        modifier = if (onClick == null) Modifier else Modifier.opens("Open file", Role.Button, onClick, onLongPress),
        description = "File $name, $kind",
    )
}

/** A file in the composer's strip and in a sent message: its glyph, name and one line about it. */
@Composable
internal fun AttachmentCard(
    icon: ImageVector,
    name: String,
    detail: String,
    description: String,
    modifier: Modifier = Modifier,
    least: Dp = 56.dp,
) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .heightIn(min = least)
            .clip(CardShape)
            .background(colors.muted)
            .border(TroupeHairline.Thin, colors.border, CardShape)
            .then(modifier)
            .padding(start = 12.dp, top = 8.dp, end = 18.dp, bottom = 8.dp)
            .semantics(mergeDescendants = true) { contentDescription = description },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = colors.secondaryForeground, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f, fill = false)) {
            Text(name, style = TroupeTheme.typography.row.copy(fontSize = 13.sp, lineHeight = 18.sp), color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, style = TroupeTheme.typography.caption.copy(fontSize = 11.sp, lineHeight = 14.sp), color = colors.mutedForeground, maxLines = 1)
        }
    }
}

/** `getMediaCategory`'s glyph, with the two this icon set has no drawing for as the paperclip. */
private fun fileGlyph(mimeType: String?): ImageVector = when {
    mimeType == null -> TroupeIcons.Paperclip
    mimeType.startsWith("image/") -> TroupeIcons.ImageIcon
    mimeType.startsWith("text/") || mimeType.startsWith("application/") -> TroupeIcons.FileText
    else -> TroupeIcons.Paperclip
}

/** The card's second line: "PDF" from the name, else what the mime type says. */
internal fun fileKind(name: String, mimeType: String?): String {
    val extension = fileExtension(name)
    return when {
        extension.length in 1..MAX_EXTENSION -> extension.uppercase()
        mimeType == null -> "File"
        mimeType.startsWith("image/") -> "Image"
        mimeType.startsWith("video/") -> "Video"
        mimeType.startsWith("audio/") -> "Audio"
        mimeType.startsWith("text/") -> "Text"
        else -> "File"
    }
}

private const val MAX_EXTENSION = 6
