package dev.usetroupe.android.ui

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import dev.usetroupe.android.feature.chat.transcript.media.mediaMime
import java.io.InputStream
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.util.Locale

/** The PWA's video ceiling (`MEDIA_MAX_BYTES`), for anything saved or shared. */
private const val EXPORT_MAX_BYTES = 100L * 1024 * 1024

/** Under `composer/`, the only cache folder the module's FileProvider (`composer_file_paths.xml`) exposes. */
private const val SHARE_DIR = "composer/share"

/**
 * Saves [item] into the shared gallery: Pictures/Troupe, Movies/Troupe or Music/Troupe. Below
 * Android 10 that needs the storage permission, which this app doesn't ask for, so it answers
 * false there.
 */
suspend fun saveMedia(context: Context, item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?): Boolean = withContext(Dispatchers.IO) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) insertIntoMediaStore(context.applicationContext, item, open) else false
}

@RequiresApi(Build.VERSION_CODES.Q)
private suspend fun insertIntoMediaStore(context: Context, item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?): Boolean {
    val source = open(item.url) ?: return false
    return source.use { src ->
        val mime = exportMime(item, src.mime)
        val volume = MediaStore.VOLUME_EXTERNAL_PRIMARY
        val (collection: Uri, folder: String) = when (item.kind) {
            ReplyMediaKind.Image -> MediaStore.Images.Media.getContentUri(volume) to Environment.DIRECTORY_PICTURES
            ReplyMediaKind.Video -> MediaStore.Video.Media.getContentUri(volume) to Environment.DIRECTORY_MOVIES
            ReplyMediaKind.Audio -> MediaStore.Audio.Media.getContentUri(volume) to Environment.DIRECTORY_MUSIC
        }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, exportFileName(item, mime))
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Troupe")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = try {
            resolver.insert(collection, values)
        } catch (_: IllegalArgumentException) {
            null
        } ?: return false
        val copied = try {
            resolver.openOutputStream(uri)?.use { copyCapped(src.source.inputStream(), it) } == true
        } catch (_: IOException) {
            false
        }
        if (copied) {
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } else {
            resolver.delete(uri, null, null)
        }
        copied
    }
}

/**
 * Copies [item] into the cache and opens the share sheet on it through the composer's
 * FileProvider. False when the bytes couldn't be fetched or nothing can receive them. The
 * previous share's file is dropped first, so the folder holds one file at most.
 */
suspend fun shareMedia(context: Context, item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?): Boolean {
    val app = context.applicationContext
    val (file, mime) = withContext(Dispatchers.IO) { writeShareFile(app, item, open) } ?: return false
    val uri = FileProvider.getUriForFile(app, "${app.packageName}.composer.files", file)
    val send = Intent(Intent.ACTION_SEND).apply {
        type = mime
        putExtra(Intent.EXTRA_STREAM, uri)
        clipData = ClipData.newRawUri("", uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    val chooser = Intent.createChooser(send, null).apply {
        if (context !is Activity) addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    return try {
        context.startActivity(chooser)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
}

private suspend fun writeShareFile(context: Context, item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?): Pair<File, String>? {
    val dir = File(context.cacheDir, SHARE_DIR)
    dir.deleteRecursively()
    if (!dir.mkdirs() && !dir.isDirectory) return null
    val source = open(item.url) ?: return null
    return source.use { src ->
        val mime = exportMime(item, src.mime)
        val file = File(dir, exportFileName(item, mime))
        val copied = try {
            file.outputStream().use { copyCapped(src.source.inputStream(), it) }
        } catch (_: IOException) {
            false
        }
        if (copied) {
            file to mime
        } else {
            file.delete()
            null
        }
    }
}

/**
 * The served mime when it matches the item's kind, else the one the url implies, else a common
 * default. MediaStore refuses a mime outside its collection's family.
 */
private fun exportMime(item: ReplyMediaItem, served: String?): String {
    val family = when (item.kind) {
        ReplyMediaKind.Image -> "image/"
        ReplyMediaKind.Video -> "video/"
        ReplyMediaKind.Audio -> "audio/"
    }
    return listOfNotNull(served?.lowercase(Locale.ROOT), mediaMime(item.url)).firstOrNull { it.startsWith(family) }
        ?: when (item.kind) {
            ReplyMediaKind.Image -> "image/jpeg"
            ReplyMediaKind.Video -> "video/mp4"
            ReplyMediaKind.Audio -> "audio/mpeg"
        }
}

/** The file's or the url's own name when it has a usable one, else `troupe-<time>`; the extension follows [mime]. */
private fun exportFileName(item: ReplyMediaItem, mime: String): String {
    val ext = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime) ?: mime.substringAfter('/').substringBefore('+')
    val own = ComputerFile.of(item.url)?.name
        ?: item.url.trim().takeIf { it.startsWith("https://", ignoreCase = true) }?.substringBefore('#')?.substringBefore('?')?.substringAfterLast('/')
    val stem = own.orEmpty().substringBeforeLast('.').replace(Regex("[^A-Za-z0-9._-]"), "_").take(64)
    val name = stem.trim('.', '_').ifEmpty { "troupe-${System.currentTimeMillis()}" }
    return "$name.$ext"
}

/** Copies [input] into [out]; false once it passes [EXPORT_MAX_BYTES] or the read fails. */
private fun copyCapped(input: InputStream, out: OutputStream): Boolean {
    val buffer = ByteArray(64 * 1024)
    var total = 0L
    return try {
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > EXPORT_MAX_BYTES) return false
            out.write(buffer, 0, read)
        }
        true
    } catch (_: IOException) {
        false
    }
}
