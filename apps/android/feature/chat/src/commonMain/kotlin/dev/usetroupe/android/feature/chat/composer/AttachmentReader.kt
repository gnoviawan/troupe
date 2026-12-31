package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import dev.usetroupe.android.core.data.composer.MAX_EMBED_BYTES
import dev.usetroupe.android.core.data.composer.MAX_IMAGE_BYTES
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.guessMimeType
import dev.usetroupe.android.core.data.composer.isImageMime
import dev.usetroupe.android.core.data.composer.isTextLike
import dev.usetroupe.android.core.model.platform.randomUuid
import kotlin.io.encoding.Base64

/** A file the user picked, as the phone hands it over. Each may be null when the phone does not say. */
internal interface PickedFile {
    val name: String?
    val size: Long?
    val mime: String?

    /** Its first [limit] bytes; null when it does not open. */
    fun start(limit: Long): ByteArray?

    /** The picture in it, null when the phone knows none. Only a [jpeg] can say that it stands on its side. */
    fun picture(jpeg: Boolean): PickedPicture?
}

internal interface PickedPicture {
    val longEdge: Int

    /** It stands upright, and says nothing of itself that the phone knows a person may not mean to send. */
    val plain: Boolean

    /** It again, upright and at most [maxEdge] on its long edge. */
    fun jpeg(maxEdge: Int, quality: Int): ByteArray?
}

/**
 * Reads a picked file into an attachment (`chat-attachments.ts` limits): an image becomes a JPEG of
 * at most [MAX_EDGE_PX] on its long edge at quality [JPEG_QUALITY], unless it is already a small
 * PNG, JPEG, WebP or GIF; a text-like file of at most 512 KiB becomes embedded text; anything else
 * is refused with a short reason.
 */
internal object AttachmentReader {
    /** The long-edge cap for a sent photo, so a frame stays a few hundred KB. */
    const val MAX_EDGE_PX = 2048

    const val JPEG_QUALITY = 85

    /** An image at most this big, within [MAX_EDGE_PX] and [PickedPicture.plain], goes as it is. */
    private const val PASSTHROUGH_BYTES = 1L * 1024 * 1024

    private val PASSTHROUGH_MIME = setOf("image/png", "image/jpeg", "image/webp", "image/gif")

    /** Blocks while it reads. Whatever [open] or the file throws is a refusal. */
    fun read(fallbackName: String? = null, open: () -> PickedFile): AssistEvent = runCatching {
        val file = open()
        val name = file.name ?: fallbackName ?: "attachment"
        val mime = file.mime ?: guessMimeType(name)
        when {
            isImageMime(mime) && mime != "image/svg+xml" -> readImage(file, name, mime)
            isTextLike(name, mime) -> readText(file, name, mime)
            else -> AssistEvent.Refused("$name can't be attached. Pick a photo or a text file.")
        }
    }.getOrElse { AssistEvent.Refused("That file could not be read.") }

    private fun readText(file: PickedFile, name: String, mime: String): AssistEvent {
        file.size?.let { if (it > MAX_EMBED_BYTES) return tooBig(name) }
        val bytes = file.start(MAX_EMBED_BYTES + 1) ?: return unreadable(name)
        if (bytes.size > MAX_EMBED_BYTES) return tooBig(name)
        val textMime = if (mime == "application/octet-stream") guessMimeType(name) else mime
        return AssistEvent.Attach(PendingAttachment.TextFile(randomUuid(), name, textMime, bytes.decodeToString()))
    }

    private fun tooBig(name: String) = AssistEvent.Refused("$name is over 512 KB. Attach a smaller text file.")

    private fun unreadable(name: String) = AssistEvent.Refused("$name could not be read.")

    private fun readImage(file: PickedFile, name: String, mime: String): AssistEvent {
        val picture = file.picture(jpeg = mime == "image/jpeg") ?: return unreadable(name)
        val size = file.size
        val small = size != null && size <= PASSTHROUGH_BYTES && picture.longEdge <= MAX_EDGE_PX && picture.plain && mime in PASSTHROUGH_MIME
        val (bytes, sentMime, sentName) = if (small) {
            val raw = file.start(PASSTHROUGH_BYTES + 1) ?: return unreadable(name)
            Triple(raw, mime, name)
        } else {
            val jpeg = picture.jpeg(MAX_EDGE_PX, JPEG_QUALITY) ?: return unreadable(name)
            Triple(jpeg, "image/jpeg", name.substringBeforeLast('.') + ".jpg")
        }
        if (bytes.size > MAX_IMAGE_BYTES) return AssistEvent.Refused("$name is over 10 MB.")
        return AssistEvent.Attach(PendingAttachment.Image(randomUuid(), sentName, sentMime, Base64.encode(bytes)))
    }
}

/** Opens a picker of the phone, or its camera. What was picked comes back as [AssistEvent.Attach] or [AssistEvent.Refused]. */
@Composable
internal expect fun rememberAttachmentPickers(onAssist: (AssistEvent) -> Unit): (AttachSource) -> Unit
