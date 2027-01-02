package dev.usetroupe.android.feature.chat.composer

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import dev.usetroupe.android.core.data.composer.MAX_EMBED_BYTES
import dev.usetroupe.android.core.data.composer.MAX_IMAGE_BYTES
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.guessMimeType
import dev.usetroupe.android.core.data.composer.isImageMime
import dev.usetroupe.android.core.data.composer.isTextLike
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.util.UUID
import kotlin.math.max
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The system pickers behind the sheet's tiles: Photo is the photo picker, Camera takes a picture
 * into this app's cache through its FileProvider (asking for the camera permission first, which the
 * app declares for QR pairing), File is the document picker. Place it where it stays composed
 * while a picker is open (the overlays, not the sheet). The read runs off the main thread and
 * comes back as [AssistEvent.Attach] or [AssistEvent.Refused].
 */
@Composable
internal fun rememberAttachmentPickers(onAssist: (AssistEvent) -> Unit): (AttachSource) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var cameraTarget by rememberSaveable { mutableStateOf<String?>(null) }
    fun read(uri: Uri, fallbackName: String? = null) {
        scope.launch {
            val event = withContext(Dispatchers.IO) { AttachmentReader.read(context.contentResolver, uri, fallbackName) }
            onAssist(event)
        }
    }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let { read(it) } }
    val document = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { read(it) } }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { saved ->
        val target = cameraTarget
        cameraTarget = null
        if (saved && target != null) read(Uri.parse(target), fallbackName = "photo.jpg")
    }
    fun openCamera() {
        val uri = runCatching { AttachmentReader.cameraUri(context) }.getOrNull()
            ?: return onAssist(AssistEvent.Refused(CAMERA_FAILED))
        cameraTarget = uri.toString()
        try {
            camera.launch(uri)
        } catch (_: ActivityNotFoundException) {
            cameraTarget = null
            onAssist(AssistEvent.Refused("No camera app on this phone."))
        }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) openCamera() else onAssist(AssistEvent.Refused("Troupe needs the camera permission to take a photo."))
    }
    return remember(photo, document, permission) {
        { source ->
            when (source) {
                AttachSource.Photo -> try {
                    photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                } catch (_: ActivityNotFoundException) {
                    onAssist(AssistEvent.Refused("No photo picker on this phone."))
                }
                AttachSource.File -> try {
                    document.launch(arrayOf("*/*"))
                } catch (_: ActivityNotFoundException) {
                    onAssist(AssistEvent.Refused("No file picker on this phone."))
                }
                AttachSource.Camera ->
                    if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                        openCamera()
                    } else {
                        permission.launch(Manifest.permission.CAMERA)
                    }
            }
        }
    }
}

private const val CAMERA_FAILED = "The camera could not save a photo."

/**
 * Reads a picked uri into an attachment (`chat-attachments.ts` limits): an image becomes a JPEG of
 * at most [MAX_EDGE_PX] on its long edge at quality [JPEG_QUALITY], unless it is already a small
 * PNG, JPEG, WebP or GIF; a text-like file of at most 512 KiB becomes embedded text; anything else
 * is refused with a short reason.
 */
internal object AttachmentReader {
    /** The long-edge cap for a sent photo, so a frame stays a few hundred KB. */
    const val MAX_EDGE_PX = 2048

    const val JPEG_QUALITY = 85

    /** An image at most this big, within [MAX_EDGE_PX] and upright, goes as it is. */
    private const val PASSTHROUGH_BYTES = 1L * 1024 * 1024

    private val PASSTHROUGH_MIME = setOf("image/png", "image/jpeg", "image/webp", "image/gif")

    /** The FileProvider authority declared in this module's manifest. */
    fun authority(context: Context): String = "${context.packageName}.composer.files"

    /** A fresh cache file for the camera to write, as a content uri. */
    fun cameraUri(context: Context): Uri {
        val dir = File(context.cacheDir, "composer").apply { mkdirs() }
        val file = File(dir, "photo-${System.currentTimeMillis()}.jpg")
        return FileProvider.getUriForFile(context, authority(context), file)
    }

    fun read(resolver: ContentResolver, uri: Uri, fallbackName: String? = null): AssistEvent = runCatching {
        val (shownName, size) = describe(resolver, uri)
        val name = shownName ?: fallbackName ?: "attachment"
        val mime = resolver.getType(uri) ?: guessMimeType(name)
        when {
            isImageMime(mime) && mime != "image/svg+xml" -> readImage(resolver, uri, name, mime, size)
            isTextLike(name, mime) -> readText(resolver, uri, name, mime, size)
            else -> AssistEvent.Refused("$name can't be attached. Pick a photo or a text file.")
        }
    }.getOrElse { AssistEvent.Refused("That file could not be read.") }

    private fun describe(resolver: ContentResolver, uri: Uri): Pair<String?, Long?> =
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) return@use null to null
            val name = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let(cursor::getString)
            val size = cursor.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !cursor.isNull(it) }?.let(cursor::getLong)
            name to size
        } ?: (null to null)

    private fun readText(resolver: ContentResolver, uri: Uri, name: String, mime: String, size: Long?): AssistEvent {
        if (size != null && size > MAX_EMBED_BYTES) return tooBig(name)
        val bytes = resolver.openInputStream(uri)?.use { it.readAtMost(MAX_EMBED_BYTES + 1) } ?: return unreadable(name)
        if (bytes.size > MAX_EMBED_BYTES) return tooBig(name)
        val textMime = if (mime == "application/octet-stream") guessMimeType(name) else mime
        return AssistEvent.Attach(PendingAttachment.TextFile(UUID.randomUUID().toString(), name, textMime, bytes.decodeToString()))
    }

    private fun tooBig(name: String) = AssistEvent.Refused("$name is over 512 KB. Attach a smaller text file.")

    private fun unreadable(name: String) = AssistEvent.Refused("$name could not be read.")

    private fun readImage(resolver: ContentResolver, uri: Uri, name: String, mime: String, size: Long?): AssistEvent {
        // A bounds-only decode always returns null; the size comes back in the options.
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        val stream = resolver.openInputStream(uri) ?: return unreadable(name)
        stream.use { BitmapFactory.decodeStream(it, null, bounds) }
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return unreadable(name)
        val rotation = if (mime == "image/jpeg") resolver.openInputStream(uri)?.use(::exifRotation) ?: 0 else 0
        val longEdge = max(bounds.outWidth, bounds.outHeight)
        val small = size != null && size <= PASSTHROUGH_BYTES && longEdge <= MAX_EDGE_PX && rotation == 0 && mime in PASSTHROUGH_MIME
        val (bytes, sentMime, sentName) = if (small) {
            val raw = resolver.openInputStream(uri)?.use { it.readAtMost(PASSTHROUGH_BYTES + 1) } ?: return unreadable(name)
            Triple(raw, mime, name)
        } else {
            val jpeg = downscale(resolver, uri, longEdge, rotation) ?: return unreadable(name)
            Triple(jpeg, "image/jpeg", name.substringBeforeLast('.') + ".jpg")
        }
        if (bytes.size > MAX_IMAGE_BYTES) return AssistEvent.Refused("$name is over 10 MB.")
        val data = Base64.encodeToString(bytes, Base64.NO_WRAP)
        return AssistEvent.Attach(PendingAttachment.Image(UUID.randomUUID().toString(), sentName, sentMime, data))
    }

    private fun downscale(resolver: ContentResolver, uri: Uri, longEdge: Int, rotation: Int): ByteArray? {
        var sample = 1
        while (longEdge / (sample * 2) >= MAX_EDGE_PX) sample *= 2
        val decoded = resolver.openInputStream(uri)?.use {
            BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample })
        } ?: return null
        val scale = MAX_EDGE_PX.toFloat() / max(decoded.width, decoded.height)
        val matrix = Matrix().apply {
            if (scale < 1f) postScale(scale, scale)
            if (rotation != 0) postRotate(rotation.toFloat())
        }
        val shaped = if (matrix.isIdentity) decoded else Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
        val out = ByteArrayOutputStream()
        shaped.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, out)
        if (shaped !== decoded) shaped.recycle()
        decoded.recycle()
        return out.toByteArray()
    }

    private fun exifRotation(stream: InputStream): Int =
        when (ExifInterface(stream).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90
            ExifInterface.ORIENTATION_ROTATE_180 -> 180
            ExifInterface.ORIENTATION_ROTATE_270 -> 270
            else -> 0
        }

    private fun InputStream.readAtMost(limit: Long): ByteArray {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        var total = 0L
        while (total < limit) {
            val read = read(buffer, 0, minOf(buffer.size.toLong(), limit - total).toInt())
            if (read < 0) break
            out.write(buffer, 0, read)
            total += read
        }
        return out.toByteArray()
    }
}
