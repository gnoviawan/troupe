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
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import dev.usetroupe.android.feature.chat.ioDispatcher
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import kotlin.math.max
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal actual val PicksFiles: Boolean get() = true

/**
 * The system pickers behind the sheet's tiles: Photo is the photo picker, Camera takes a picture
 * into this app's cache through its FileProvider (asking for the camera permission first, which the
 * app declares for QR pairing), File is the document picker. Place it where it stays composed
 * while a picker is open (the overlays, not the sheet). The read runs off the main thread and
 * comes back as [AssistEvent.Attach] or [AssistEvent.Refused].
 */
@Composable
internal actual fun rememberAttachmentPickers(onAssist: (AssistEvent) -> Unit): (AttachSource) -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var cameraTarget by rememberSaveable { mutableStateOf<String?>(null) }
    fun read(uri: Uri, fallbackName: String? = null) {
        scope.launch {
            val event = withContext(ioDispatcher) { AttachmentReader.read(fallbackName) { PickedUri(context.contentResolver, uri) } }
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
        val uri = runCatching { cameraUri(context) }.getOrNull()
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

/** A fresh cache file for the camera to write, as a content uri of the FileProvider in this module's manifest. */
private fun cameraUri(context: Context): Uri {
    val dir = File(context.cacheDir, "composer").apply { mkdirs() }
    val file = File(dir, "photo-${System.currentTimeMillis()}.jpg")
    return FileProvider.getUriForFile(context, "${context.packageName}.composer.files", file)
}

/** A picked uri as the [AttachmentReader] reads it. */
internal class PickedUri(private val resolver: ContentResolver, private val uri: Uri) : PickedFile {
    private val described: Pair<String?, Long?> =
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) return@use null to null
            val name = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let(cursor::getString)
            val size = cursor.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !cursor.isNull(it) }?.let(cursor::getLong)
            name to size
        } ?: (null to null)

    override val name: String? get() = described.first
    override val size: Long? get() = described.second
    override val mime: String? = resolver.getType(uri)

    override fun start(limit: Long): ByteArray? = open { it.readAtMost(limit) }

    override fun picture(jpeg: Boolean): PickedPicture? {
        // A bounds-only decode always returns null; the size comes back in the options.
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        open { BitmapFactory.decodeStream(it, null, bounds) }
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val rotation = if (jpeg) open(::exifRotation) ?: 0 else 0
        val edge = max(bounds.outWidth, bounds.outHeight)
        return object : PickedPicture {
            override val longEdge = edge
            override val upright = rotation == 0

            override fun jpeg(maxEdge: Int, quality: Int): ByteArray? = downscale(edge, rotation, maxEdge, quality)
        }
    }

    private fun downscale(longEdge: Int, rotation: Int, maxEdge: Int, quality: Int): ByteArray? {
        var sample = 1
        while (longEdge / (sample * 2) >= maxEdge) sample *= 2
        val decoded = open { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) } ?: return null
        val scale = maxEdge.toFloat() / max(decoded.width, decoded.height)
        val matrix = Matrix().apply {
            if (scale < 1f) postScale(scale, scale)
            if (rotation != 0) postRotate(rotation.toFloat())
        }
        val shaped = if (matrix.isIdentity) decoded else Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
        val out = ByteArrayOutputStream()
        shaped.compress(Bitmap.CompressFormat.JPEG, quality, out)
        if (shaped !== decoded) shaped.recycle()
        decoded.recycle()
        return out.toByteArray()
    }

    private fun <T> open(read: (InputStream) -> T): T? = resolver.openInputStream(uri)?.use(read)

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
