package dev.usetroupe.android.ui

import androidx.compose.ui.graphics.asSkiaBitmap
import dev.usetroupe.android.core.design.decodePicture
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import dev.usetroupe.android.platform.SaveResult
import dev.usetroupe.android.platform.ioDispatcher
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.Path
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.Photos.PHAccessLevelAddOnly
import platform.Photos.PHAssetCreationRequest
import platform.Photos.PHAssetResourceTypePhoto
import platform.Photos.PHAssetResourceTypeVideo
import platform.Photos.PHAuthorizationStatusAuthorized
import platform.Photos.PHPhotoLibrary
import platform.UIKit.UIActivityViewController
import platform.UIKit.UIViewController
import platform.UniformTypeIdentifiers.UTType

/** More than a screen has. The phone draws no larger one of an SVG anyway. */
private const val DRAWN_PX = 2048

/** What Photos takes as it is. */
private val PhotoTypes = setOf("image/png", "image/jpeg", "image/gif", "image/webp", "image/heic", "image/heif", "image/tiff")

/** The file of a share stays until the next one, for an app that is slow to take it. */
private val shared: Path get() = FileSystem.SYSTEM_TEMPORARY_DIRECTORY / "share"

/** Adds the picture or video of [item] to the person's photos. The first time iOS asks them; the app never sees what else is there. */
internal suspend fun saveMedia(item: ReplyMediaItem, loader: ReplyMediaLoader): SaveResult {
    if (!mayAddPhotos()) return SaveResult.NotAllowed
    val folder = FileSystem.SYSTEM_TEMPORARY_DIRECTORY / "save-${NSUUID().UUIDString}"
    try {
        val file = loader.export(item, folder, ::extensionOf) ?: return SaveResult.Failed
        val path = if (item.kind == ReplyMediaKind.Image && file.mime !in PhotoTypes) drawn(file.path) ?: return SaveResult.Failed else file.path
        return if (addToPhotos(path, item.kind)) SaveResult.Saved else SaveResult.Failed
    } finally {
        FileSystem.SYSTEM.deleteRecursively(folder, mustExist = false)
    }
}

/** Opens the system's share sheet over [page] with the file of [item]. False when its bytes cannot be had. */
internal suspend fun shareMedia(page: UIViewController, item: ReplyMediaItem, loader: ReplyMediaLoader): Boolean {
    val file = loader.export(item, shared, ::extensionOf) ?: return false
    val sheet = UIActivityViewController(listOf(NSURL.fileURLWithPath(file.path.toString())), applicationActivities = null)
    page.presentViewController(sheet, animated = true, completion = null)
    return true
}

/** As a file of that type is called on every other system: iOS says `jpeg`. */
private fun extensionOf(mime: String): String? = if (mime == "image/jpeg") "jpg" else UTType.typeWithMIMEType(mime)?.preferredFilenameExtension

private suspend fun mayAddPhotos(): Boolean = suspendCancellableCoroutine { answer ->
    PHPhotoLibrary.requestAuthorizationForAccessLevel(PHAccessLevelAddOnly) { answer.resume(it == PHAuthorizationStatusAuthorized) }
}

private suspend fun addToPhotos(file: Path, kind: ReplyMediaKind): Boolean = suspendCancellableCoroutine { answer ->
    val type = if (kind == ReplyMediaKind.Video) PHAssetResourceTypeVideo else PHAssetResourceTypePhoto
    PHPhotoLibrary.sharedPhotoLibrary().performChanges(
        { PHAssetCreationRequest.creationRequestForAsset().addResourceWithType(type, fileURL = NSURL.fileURLWithPath(file.toString()), options = null) },
        completionHandler = { added, _ -> answer.resume(added) },
    )
}

/** [other] as a PNG beside it: the photo library takes no drawings, nor every kind of picture. */
private suspend fun drawn(other: Path): Path? = withContext(ioDispatcher) {
    val picture = decodePicture(FileSystem.SYSTEM.read(other) { readByteArray() }, DRAWN_PX) ?: return@withContext null
    val png = Image.makeFromBitmap(picture.asSkiaBitmap()).encodeToData(EncodedImageFormat.PNG)?.bytes ?: return@withContext null
    (other.parent!! / "${other.name.substringBeforeLast('.')}.png").also { FileSystem.SYSTEM.write(it) { write(png) } }
}
