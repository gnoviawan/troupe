package dev.usetroupe.android.feature.chat.composer

import android.Manifest
import android.app.Activity
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import dev.usetroupe.android.core.data.composer.PendingAttachment
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The top of the Add sheet: the phone's latest photos, if it shares them. */
@Immutable
sealed interface RecentPhotos {
    /** The phone has not shared its photos with Troupe. [blocked]: it does not ask any more, so only its settings can change that. */
    @Immutable
    data class NeedsAccess(val blocked: Boolean = false) : RecentPhotos

    data object Loading : RecentPhotos

    /** [partial]: Android 14's "Select photos" access, so the row offers to pick more. */
    @Immutable
    data class Shown(val photos: List<RecentPhoto>, val partial: Boolean = false) : RecentPhotos
}

/** One recent photo; [id] is its content uri, which a pick keeps as the attachment id. */
@Immutable
data class RecentPhoto(val id: String, val thumbnail: ImageBitmap?)

/** The recent photos and what the row's taps do. */
@Immutable
class RecentPhotoSource(
    val photos: RecentPhotos,
    /** Ask for photo access, or for more photos after a partial grant; the phone's settings when it does not ask any more. */
    val allow: () -> Unit,
    /** Attach the photo, or take it out when [attached] already holds it. */
    val toggle: (photo: RecentPhoto, attached: Boolean) -> Unit,
)

private const val RECENT_LIMIT = 12
private const val THUMB_EDGE = 240

/** What this Android version asks for to read photos: media images from 13, plus partial access from 14. */
internal fun photoPermissions(sdk: Int = Build.VERSION.SDK_INT): Array<String> = when {
    sdk >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE ->
        arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
    sdk >= Build.VERSION_CODES.TIRAMISU -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES)
    else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
}

private enum class PhotoAccess { None, Partial, Full }

private fun photoAccess(context: Context): PhotoAccess {
    fun granted(permission: String) = ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED
    val sdk = Build.VERSION.SDK_INT
    return when {
        sdk >= Build.VERSION_CODES.TIRAMISU && granted(Manifest.permission.READ_MEDIA_IMAGES) -> PhotoAccess.Full
        sdk >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE && granted(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED) -> PhotoAccess.Partial
        sdk < Build.VERSION_CODES.TIRAMISU && granted(Manifest.permission.READ_EXTERNAL_STORAGE) -> PhotoAccess.Full
        else -> PhotoAccess.None
    }
}

/** Android wants the app to explain the photo permission: the user said no once, and it can still be asked. */
private fun explainsPhotos(context: Context): Boolean {
    var here = context
    while (here !is Activity) here = (here as? ContextWrapper)?.baseContext ?: return false
    return photoPermissions().any { ActivityCompat.shouldShowRequestPermissionRationale(here, it) }
}

/**
 * The phone's latest photos from MediaStore, read each time the sheet opens ([visible]), after a
 * permission answer and on the way back to the app. Nothing is asked until the user taps the row. A
 * pick reads the photo the way the Photos row does ([AttachmentReader]) and attaches it under its uri, so the row can
 * show which photos are already in the draft.
 */
@Composable
internal fun rememberRecentPhotos(visible: Boolean, onAssist: (AssistEvent) -> Unit): RecentPhotoSource {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val assist by rememberUpdatedState(onAssist)
    var reads by remember { mutableIntStateOf(0) }
    var explained by remember { mutableStateOf(false) }
    var blocked by rememberSaveable { mutableStateOf(false) }
    var photos by remember {
        mutableStateOf<RecentPhotos>(if (photoAccess(context) == PhotoAccess.None) RecentPhotos.NeedsAccess(blocked) else RecentPhotos.Loading)
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        // Android tells it apart only like this: no reason to explain before nor after means that nobody was asked.
        blocked = photoAccess(context) == PhotoAccess.None && !explained && !explainsPhotos(context)
        reads++
    }
    // Back from the phone's settings, where the access can have changed.
    LifecycleResumeEffect(Unit) {
        reads++
        onPauseOrDispose { }
    }
    LaunchedEffect(visible, reads) {
        if (!visible) return@LaunchedEffect
        val access = photoAccess(context)
        if (access == PhotoAccess.None) {
            photos = RecentPhotos.NeedsAccess(blocked)
            return@LaunchedEffect
        }
        val loaded = withContext(Dispatchers.IO) { runCatching { latestPhotos(context.contentResolver) }.getOrDefault(emptyList()) }
        photos = RecentPhotos.Shown(loaded, partial = access == PhotoAccess.Partial)
    }
    return remember(photos, ask) {
        RecentPhotoSource(
            photos = photos,
            allow = {
                if ((photos as? RecentPhotos.NeedsAccess)?.blocked == true) {
                    context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))
                } else {
                    explained = explainsPhotos(context)
                    ask.launch(photoPermissions())
                }
            },
            toggle = { photo, attached ->
                if (attached) {
                    assist(AssistEvent.RemoveAttachment(photo.id))
                } else {
                    scope.launch {
                        val event = withContext(Dispatchers.IO) { AttachmentReader.read(context.contentResolver, Uri.parse(photo.id)) }
                        assist(event.keyedBy(photo.id))
                    }
                }
            },
        )
    }
}

private fun AssistEvent.keyedBy(id: String): AssistEvent = when (this) {
    is AssistEvent.Attach -> AssistEvent.Attach(
        when (val a = attachment) {
            is PendingAttachment.Image -> a.copy(id = id)
            is PendingAttachment.TextFile -> a.copy(id = id)
            is PendingAttachment.Kept -> a.copy(id = id)
        },
    )
    else -> this
}

private fun latestPhotos(resolver: ContentResolver): List<RecentPhoto> {
    val collection = MediaStore.Images.Media.EXTERNAL_CONTENT_URI
    val ids = resolver.query(
        collection,
        arrayOf(MediaStore.Images.Media._ID),
        null,
        null,
        "${MediaStore.Images.Media.DATE_ADDED} DESC",
    )?.use { cursor ->
        val column = cursor.getColumnIndexOrThrow(MediaStore.Images.Media._ID)
        buildList { while (size < RECENT_LIMIT && cursor.moveToNext()) add(cursor.getLong(column)) }
    }.orEmpty()
    return ids.map { id ->
        val uri = ContentUris.withAppendedId(collection, id)
        RecentPhoto(uri.toString(), runCatching { thumbnail(resolver, uri, id) }.getOrNull()?.asImageBitmap())
    }
}

@Suppress("DEPRECATION")
private fun thumbnail(resolver: ContentResolver, uri: Uri, id: Long): Bitmap? =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        resolver.loadThumbnail(uri, Size(THUMB_EDGE, THUMB_EDGE), null)
    } else {
        MediaStore.Images.Thumbnails.getThumbnail(resolver, id, MediaStore.Images.Thumbnails.MINI_KIND, BitmapFactory.Options())
    }
