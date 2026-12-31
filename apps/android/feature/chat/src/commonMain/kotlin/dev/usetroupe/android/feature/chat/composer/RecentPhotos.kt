package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.ImageBitmap
import dev.usetroupe.android.core.data.composer.PendingAttachment

/** The top of the Add sheet: the phone's latest photos, if it shares them. */
@Immutable
sealed interface RecentPhotos {
    /** The phone has not shared its photos with Troupe. [blocked]: it does not ask any more, so only its settings can change that. */
    @Immutable
    data class NeedsAccess(val blocked: Boolean = false) : RecentPhotos

    /** The phone's own picker is the only way to its photos. */
    data object OnlyPicker : RecentPhotos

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

/** A photo of the strip is attached under its own [id], so the strip can show which are in the draft. */
internal fun AssistEvent.keyedBy(id: String): AssistEvent = when (this) {
    is AssistEvent.Attach -> AssistEvent.Attach(
        when (val a = attachment) {
            is PendingAttachment.Image -> a.copy(id = id)
            is PendingAttachment.TextFile -> a.copy(id = id)
            is PendingAttachment.Kept -> a.copy(id = id)
        },
    )
    else -> this
}

/** The phone's latest photos, read again each time the sheet is [visible]. */
@Composable
internal expect fun rememberRecentPhotos(visible: Boolean, onAssist: (AssistEvent) -> Unit): RecentPhotoSource
