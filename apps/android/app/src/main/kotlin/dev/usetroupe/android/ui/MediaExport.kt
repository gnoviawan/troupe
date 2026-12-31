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
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import dev.usetroupe.android.platform.SaveResult
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okio.Path.Companion.toOkioPath
import okio.sink

/** Under `composer/`, the only cache folder the module's FileProvider (`composer_file_paths.xml`) exposes. */
private const val SHARE_DIR = "composer/share"

/**
 * Saves [item] into the shared gallery: Pictures/Troupe, Movies/Troupe or Music/Troupe. Below
 * Android 10 that needs the storage permission, which this app doesn't ask for, so it fails
 * there.
 */
suspend fun saveMedia(context: Context, item: ReplyMediaItem, loader: ReplyMediaLoader): SaveResult = withContext(Dispatchers.IO) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && insertIntoMediaStore(context.applicationContext, item, loader)) SaveResult.Saved else SaveResult.Failed
}

@RequiresApi(Build.VERSION_CODES.Q)
private suspend fun insertIntoMediaStore(context: Context, item: ReplyMediaItem, loader: ReplyMediaLoader): Boolean {
    return loader.read(item.url) { src ->
        val mime = exportMime(item, src.mime)
        val volume = MediaStore.VOLUME_EXTERNAL_PRIMARY
        val (collection: Uri, folder: String) = when (item.kind) {
            ReplyMediaKind.Image -> MediaStore.Images.Media.getContentUri(volume) to Environment.DIRECTORY_PICTURES
            ReplyMediaKind.Video -> MediaStore.Video.Media.getContentUri(volume) to Environment.DIRECTORY_MOVIES
            ReplyMediaKind.Audio -> MediaStore.Audio.Media.getContentUri(volume) to Environment.DIRECTORY_MUSIC
        }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, exportFileName(item, mime, ::extensionOf))
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Troupe")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val resolver = context.contentResolver
        val uri = try {
            resolver.insert(collection, values)
        } catch (_: IllegalArgumentException) {
            null
        } ?: return@read false
        val copied = try {
            resolver.openOutputStream(uri)?.let { copyCapped(src.source, it.sink()) } == true
        } catch (_: IOException) {
            false
        }
        if (copied) {
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } else {
            resolver.delete(uri, null, null)
        }
        copied
    } == true
}

/**
 * Copies [item] into the cache and opens the share sheet on it through the composer's
 * FileProvider. False when the bytes couldn't be fetched or nothing can receive them. The
 * previous share's file is dropped first, so the folder holds one file at most.
 */
suspend fun shareMedia(context: Context, item: ReplyMediaItem, loader: ReplyMediaLoader): Boolean {
    val app = context.applicationContext
    val file = loader.export(item, File(app.cacheDir, SHARE_DIR).toOkioPath(), ::extensionOf) ?: return false
    val uri = FileProvider.getUriForFile(app, "${app.packageName}.composer.files", file.path.toFile())
    val send = Intent(Intent.ACTION_SEND).apply {
        type = file.mime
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

private fun extensionOf(mime: String): String? = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)
