package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

/** What a message's bubble shows next to its text: one per block that is not text. */
sealed interface SentAttachment {
    val name: String

    data class Image(override val name: String, val media: SentMedia) : SentAttachment

    data class Video(override val name: String, val media: SentMedia) : SentAttachment

    data class Audio(override val name: String, val media: SentMedia) : SentAttachment

    /** A file the phone can only name. */
    data class File(override val name: String, val mimeType: String?) : SentAttachment

    /** Embedded text, cut at [MAX_SHOWN_TEXT]. */
    data class TextFile(override val name: String, val text: String) : SentAttachment
}

/**
 * Where a picture or clip comes from: base64 bytes the message carries, an `https:` address, or the
 * `file:` address of one on the computer's disk.
 *
 * A photo is megabytes of base64, and a screen compares its rows on every update. So two sources are
 * equal by length and hash, which a string keeps once computed, [url] is built only for a tile that
 * is drawn, and [toString] never holds the bytes.
 */
class SentMedia private constructor(private val mimeType: String?, private val source: String) {
    /** The address as it was written; null for bytes. A `file:` one means the disk of the chat's computer. */
    val address: String? get() = source.takeIf { mimeType == null }

    /** The address a loader takes: `https:`, or a `data:` URL around the bytes. */
    val url: String by lazy { if (mimeType == null) source else "data:$mimeType;base64,$source" }

    override fun equals(other: Any?): Boolean = this === other || other is SentMedia && mimeType == other.mimeType &&
        source.length == other.source.length && source.hashCode() == other.source.hashCode()

    override fun hashCode(): Int = source.hashCode()

    override fun toString(): String = "SentMedia(${mimeType ?: "url"}, ${source.length} chars)"

    companion object {
        fun bytes(mimeType: String, base64: String) = SentMedia(mimeType, base64)

        fun url(url: String) = SentMedia(null, url)
    }
}

/** The longest embedded text a message shows (`MAX_INLINE_RESOURCE_TEXT`). */
const val MAX_SHOWN_TEXT: Int = 32 * 1024

/** `MEDIA_MAX_BYTES` and `INLINE_MAX_BYTES`: a bigger one is a file card. */
private const val MAX_SHOWN_IMAGE_BYTES = 25L * 1024 * 1024
private const val MAX_SHOWN_VIDEO_BYTES = 100L * 1024 * 1024
private const val MAX_SHOWN_AUDIO_BYTES = 20L * 1024 * 1024

/**
 * The attachments of a prompt, in block order (`chat-media-source.ts` `chatMediaFromBlock`). [blocks]
 * are display blocks ([wireBlocksToDisplay]), so every place that shows a prompt, pending, echoed or
 * from history, gets the same list for it.
 *
 * A linked project file the text shows as a pill is not a card too: the link is how the agent reads it.
 */
fun sentAttachments(blocks: List<ContentBlock>): List<SentAttachment> = attachmentBlocks(blocks).map(::attachmentOf)

private fun attachmentBlocks(blocks: List<ContentBlock>): List<ContentBlock> {
    if (blocks.all { it is ContentBlock.Text }) return emptyList()
    val pills = promptTokens(blocks.promptText()).filterIsInstance<PromptToken.File>().mapTo(HashSet()) { it.absPath.slashed() }
    return blocks.filterNot { block ->
        block is ContentBlock.Text || block is ContentBlock.ResourceLink && fileUrlToPath(block.uri)?.slashed() in pills
    }
}

/** The same attachments back in the composer, for an edit of message [messageId]: what the send will carry again. */
fun editableAttachments(messageId: String, blocks: List<ContentBlock>): List<PendingAttachment> =
    attachmentBlocks(blocks).mapIndexed { index, block -> editable("sent:$messageId:$index", block) }

private fun editable(id: String, block: ContentBlock): PendingAttachment {
    val name = attachmentOf(block).name
    val mimeType = when (block) {
        is ContentBlock.Image -> block.mimeType
        is ContentBlock.Audio -> block.mimeType
        is ContentBlock.ResourceLink -> block.mimeType
        is ContentBlock.Resource -> block.resource.string("mimeType")
        is ContentBlock.Text, is ContentBlock.Unknown -> null
    } ?: guessMimeType(name)
    val picked = when (block) {
        is ContentBlock.Image -> PendingAttachment.Image(id, name, mimeType, block.data)
        is ContentBlock.Resource -> block.resource.string("text")?.let { PendingAttachment.TextFile(id, name, mimeType, it) }
        else -> null
    }
    // A block another app wrote can hold more than a pick does, such as the file's own address.
    return picked?.takeIf { attachmentBlock(it) == block } ?: PendingAttachment.Kept(id, name, mimeType, block)
}

/** A draft's attachment as its message will show it, under the name only this phone knows. */
fun PendingAttachment.sent(): SentAttachment = when (this) {
    is PendingAttachment.Image -> show(BlockSource("image", name, mimeType, base64 = data), Kind.Image)
    is PendingAttachment.TextFile -> SentAttachment.TextFile(name, shownText(text))
    is PendingAttachment.Kept -> attachmentOf(block)
}

/** What a message without words is called where only one line fits: a queue row, a chat list, a chat title. */
fun attachmentSummary(attachments: List<SentAttachment>): String = when {
    attachments.isEmpty() -> ""
    attachments.all { it is SentAttachment.Image } -> if (attachments.size == 1) "Photo" else "${attachments.size} photos"
    attachments.size == 1 -> attachments.single().name
    else -> "${attachments.size} attachments"
}

private fun shownText(text: String): String = if (text.length <= MAX_SHOWN_TEXT) text else text.take(MAX_SHOWN_TEXT) + "\n…"

private fun String.slashed(): String = replace('\\', '/')

/** A block's fields wherever its kind keeps them: `resource` nests them one level down. */
private class BlockSource(
    val type: String,
    val label: String? = null,
    val mimeType: String? = null,
    val uri: String? = null,
    val base64: String? = null,
    val text: String? = null,
)

private fun attachmentOf(block: ContentBlock): SentAttachment = when (block) {
    is ContentBlock.Text -> SentAttachment.TextFile("text", shownText(block.text))
    is ContentBlock.Image -> show(BlockSource("image", null, block.mimeType, block.uri, block.data), Kind.Image)
    is ContentBlock.Audio -> show(BlockSource("audio", null, block.mimeType, null, block.data), Kind.Audio)
    is ContentBlock.ResourceLink -> show(BlockSource("resource_link", block.name.ifEmpty { block.title }, block.mimeType, block.uri))
    is ContentBlock.Resource -> show(
        BlockSource(
            type = "resource",
            mimeType = block.resource.string("mimeType"),
            uri = block.resource.string("uri"),
            base64 = block.resource.string("blob"),
            text = block.resource.string("text"),
        ),
    )
    is ContentBlock.Unknown -> show(
        BlockSource(block.type.orEmpty(), block.raw.string("name") ?: block.raw.string("title"), block.raw.string("mimeType"), block.raw.string("uri")),
    )
}

private enum class Kind(val mime: String, val fallback: String, val maxBytes: Long) {
    Image("image/", "image/png", MAX_SHOWN_IMAGE_BYTES),
    Video("video/", "video/mp4", MAX_SHOWN_VIDEO_BYTES),
    Audio("audio/", "audio/mpeg", MAX_SHOWN_AUDIO_BYTES),
}

private fun show(source: BlockSource, known: Kind? = null): SentAttachment {
    val name = nameOf(source)
    if (source.text != null) {
        return SentAttachment.TextFile(name, shownText(source.text))
    }
    val kind = known ?: kindOf(source.mimeType) ?: kindOf(source.uri?.let(::shownMimeType)) ?: kindOf(source.label?.let(::shownMimeType))
    val file = SentAttachment.File(name, source.mimeType ?: source.uri?.let(::shownMimeType) ?: kind?.fallback)
    if (kind == null || source.type !in SHOWN_TYPES) return file
    val media = mediaOf(source, kind) ?: return file
    return when (kind) {
        Kind.Image -> SentAttachment.Image(name, media)
        Kind.Video -> SentAttachment.Video(name, media)
        Kind.Audio -> SentAttachment.Audio(name, media)
    }
}

private val SHOWN_TYPES = setOf("image", "audio", "resource", "resource_link")

/** The picture and clip types an extension names (`lib/media-kind.ts` `MEDIA_TYPES`). */
private val SHOWN_EXTENSIONS = mapOf(
    "png" to "image/png", "jpg" to "image/jpeg", "jpeg" to "image/jpeg", "gif" to "image/gif",
    "webp" to "image/webp", "bmp" to "image/bmp", "avif" to "image/avif", "ico" to "image/x-icon",
    "svg" to "image/svg+xml", "mp4" to "video/mp4", "m4v" to "video/mp4", "webm" to "video/webm",
    "mov" to "video/quicktime", "ogv" to "video/ogg",
)

private fun shownMimeType(address: String): String? = when {
    address.startsWith("data:", ignoreCase = true) -> null
    address.startsWith("https:", ignoreCase = true) -> SHOWN_EXTENSIONS[fileExtension(address.substringBefore('?').substringBefore('#'))]
    else -> SHOWN_EXTENSIONS[fileExtension(address)]
}

private fun kindOf(mimeType: String?): Kind? = Kind.entries.firstOrNull { mimeType?.startsWith(it.mime) == true }

/** The media itself, or null when only its name can be shown: too big, or a clip that is not in the message. */
private fun mediaOf(source: BlockSource, kind: Kind): SentMedia? {
    val data = source.base64?.trim().orEmpty()
    val inline = if (data.startsWith("data:", ignoreCase = true)) data else source.uri?.takeIf { data.isEmpty() && it.startsWith("data:", ignoreCase = true) }
    return when {
        inline != null -> parseDataUrl(inline, kind)
        data.isNotEmpty() -> sized(source.mimeType?.takeIf { it.startsWith(kind.mime) } ?: kind.fallback, data, kind)
        // An audio address stays a card, as on the web.
        kind != Kind.Audio && source.uri != null && ADDRESSES.any { source.uri.startsWith(it, ignoreCase = true) } -> SentMedia.url(source.uri)
        else -> null
    }
}

private val ADDRESSES = listOf("https:", "file:")

private fun parseDataUrl(url: String, kind: Kind): SentMedia? {
    val comma = url.indexOf(',')
    val params = if (comma < 0) return null else url.substring("data:".length, comma).split(';')
    if (params.drop(1).none { it.trim().equals("base64", ignoreCase = true) }) return if (kind == Kind.Image) SentMedia.url(url) else null
    return sized(params.first().ifEmpty { kind.fallback }, url.substring(comma + 1), kind)
}

private fun sized(mimeType: String, base64: String, kind: Kind): SentMedia? =
    if (base64.length / 4L * 3 > kind.maxBytes) null else SentMedia.bytes(mimeType, base64)

/** `blockDisplayName`: the block's own name, the last part of its address, else what it is. */
private fun nameOf(source: BlockSource): String {
    if (!source.label.isNullOrEmpty()) return source.label
    val uri = source.uri?.takeUnless { it.startsWith("data:", ignoreCase = true) }
    if (!uri.isNullOrEmpty()) {
        val last = uri.substringBefore('?').substringBefore('#').trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\')
        if (last.isNotEmpty()) return decodeUri(last) ?: last
    }
    return if (source.type == "image") "Image" else source.type
}

private fun JsonElement.string(key: String): String? = ((this as? JsonObject)?.get(key) as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull
