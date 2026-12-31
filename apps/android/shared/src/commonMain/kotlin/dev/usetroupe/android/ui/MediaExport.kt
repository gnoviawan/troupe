package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import dev.usetroupe.android.feature.chat.transcript.media.mediaMime
import okio.BufferedSource
import okio.FileSystem
import okio.IOException
import okio.Path
import okio.Sink
import okio.use

/** The PWA's video ceiling (`MEDIA_MAX_BYTES`), for anything saved or shared. */
const val EXPORT_MAX_BYTES = 100L * 1024 * 1024

/** A file of a reply for other apps. */
class ExportedMedia(val path: Path, val mime: String)

/**
 * Writes the file of [item] into [folder] and nothing else, whatever was there. Null when its bytes cannot be
 * had. [extensionOf] is what the phone calls a mime type at the end of a name.
 */
suspend fun ReplyMediaLoader.export(item: ReplyMediaItem, folder: Path, extensionOf: (mime: String) -> String?): ExportedMedia? {
    val disk = FileSystem.SYSTEM
    return read(item.url) { src ->
        val mime = exportMime(item, src.mime)
        val file = folder / exportFileName(item, mime, extensionOf)
        val written = try {
            disk.deleteRecursively(folder)
            disk.createDirectories(folder)
            copyCapped(src.source, disk.sink(file))
        } catch (_: IOException) {
            false
        }
        if (written) ExportedMedia(file, mime) else null.also { disk.delete(file, mustExist = false) }
    }
}

/**
 * The served mime when it matches the item's kind, else the one the url implies, else a common
 * default. MediaStore refuses a mime outside its collection's family.
 */
fun exportMime(item: ReplyMediaItem, served: String?): String {
    val family = when (item.kind) {
        ReplyMediaKind.Image -> "image/"
        ReplyMediaKind.Video -> "video/"
        ReplyMediaKind.Audio -> "audio/"
    }
    return listOfNotNull(served?.lowercase(), mediaMime(item.url)).firstOrNull { it.startsWith(family) }
        ?: when (item.kind) {
            ReplyMediaKind.Image -> "image/jpeg"
            ReplyMediaKind.Video -> "video/mp4"
            ReplyMediaKind.Audio -> "audio/mpeg"
        }
}

/** The file's or the url's own name when it has a usable one, else `troupe-<time>`; the extension follows [mime]. */
fun exportFileName(item: ReplyMediaItem, mime: String, extensionOf: (mime: String) -> String?): String {
    val extension = extensionOf(mime) ?: mime.substringAfter('/').substringBefore('+')
    val own = ComputerFile.of(item.url)?.name
        ?: item.url.trim().takeIf { it.startsWith("https://", ignoreCase = true) }?.substringBefore('#')?.substringBefore('?')?.substringAfterLast('/')
    val stem = own.orEmpty().substringBeforeLast('.').replace(Regex("[^A-Za-z0-9._-]"), "_").take(64)
    val name = stem.trim('.', '_').ifEmpty { "troupe-${epochMillis()}" }
    return "$name.$extension"
}

/** Copies [source] into [to] and closes that; false once it passes [EXPORT_MAX_BYTES] or a side fails. */
fun copyCapped(source: BufferedSource, to: Sink): Boolean = try {
    to.use {
        var total = 0L
        while (total <= EXPORT_MAX_BYTES) {
            // Fills the buffer that is written next.
            if (source.exhausted()) return@use true
            val part = minOf(source.buffer.size, COPY_BYTES)
            to.write(source.buffer, part)
            total += part
        }
        false
    }
} catch (_: IOException) {
    false
}

private const val COPY_BYTES = 64L * 1024
