package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.ImageBitmap
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import dev.usetroupe.android.core.design.decodePicture
import dev.usetroupe.android.core.design.parseDataUrl
import dev.usetroupe.android.feature.chat.ioDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.withContext

/**
 * A video's first frame and length. [durationMs] also answers for audio, which has no frame. One on
 * the computer is read only when it is played, so until then it has its size, or why it cannot play.
 */
@Immutable
data class VideoInfo(val poster: ImageBitmap?, val durationMs: Long?, val sizeBytes: Long? = null, val failure: MediaFailure? = null)

/** Why a picture or video is not there. */
sealed interface MediaFailure {
    data object NotFound : MediaFailure

    data class TooLarge(val size: Long?, val limit: Long?) : MediaFailure

    /** Its pixels would take more memory than this phone gives an app. The file itself is there to save. */
    data object TooManyPixels : MediaFailure

    /** The bytes came and are no picture. A file the agent is still writing looks the same. */
    data object Broken : MediaFailure

    data object Unreadable : MediaFailure

    /** The computer's Troupe is too old to send files to a phone. */
    data object HostTooOld : MediaFailure

    /** Another program on the computer has it open: it may still be written, or it stays like that. */
    data object Locked : MediaFailure

    /** The computer or the network did not answer. */
    data object NoAnswer : MediaFailure

    /** The computer is not connected, so it was not asked. It is as soon as it is back. */
    data object Away : MediaFailure

    /** The bytes are there, and of a kind this phone does not play. */
    data object NoPlayer : MediaFailure
}

/**
 * Why [name] is not shown, or with [plays] not played, in the desktop's words (`readFailureText`,
 * `ChatMedia.tsx`). The desktop cannot be too old for itself, so those words are the phone's.
 */
fun mediaFailureText(name: String, why: MediaFailure, plays: Boolean = false): String = when (why) {
    MediaFailure.NotFound -> "$name was not found"
    is MediaFailure.TooLarge -> {
        val sizes = if (why.size != null && why.limit != null) " (${formatFileSize(why.size)}, limit ${formatFileSize(why.limit)})" else ""
        "$name is too large to ${if (plays) "play" else "show"} inline$sizes"
    }
    MediaFailure.TooManyPixels -> "$name is too large to show here"
    MediaFailure.HostTooOld -> "Update Troupe on this computer to ${if (plays) "play" else "see"} $name"
    MediaFailure.Away -> "$name ${if (plays) "plays" else "shows"} here once this computer is connected"
    MediaFailure.NoPlayer -> "This phone can't play $name"
    MediaFailure.Broken, MediaFailure.Unreadable, MediaFailure.Locked, MediaFailure.NoAnswer -> "$name couldn't be read"
}

private val WorkingPauses = longArrayOf(1_000, 2_000, 4_000, 8_000, 15_000)
private val SettledPauses = longArrayOf(1_000, 3_000, 8_000, 15_000, 30_000)
private const val AWAY_PAUSE = 1_000L
private const val LOCKED_TRIES = 3
private val OfflinePauses = longArrayOf(2_000, 4_000, 8_000, 15_000)

/**
 * How long to wait before asking again after [tries] earlier tries that ended with [why], or null to
 * leave it. An agent often names a picture a moment before it has written it, so while it [works] a
 * missing one is looked for all the time, and for a minute after.
 */
fun retryPause(why: MediaFailure, tries: Int, works: Boolean): Long? = when (why) {
    MediaFailure.NotFound, MediaFailure.Broken, MediaFailure.Locked ->
        if (works) WorkingPauses[tries.coerceAtMost(WorkingPauses.lastIndex)] else SettledPauses.getOrNull(tries)
    MediaFailure.NoAnswer -> OfflinePauses[tries.coerceAtMost(OfflinePauses.lastIndex)]
    // Nothing is sent for it: only the phone's own connection is looked at.
    MediaFailure.Away -> AWAY_PAUSE
    is MediaFailure.TooLarge, MediaFailure.TooManyPixels, MediaFailure.Unreadable, MediaFailure.HostTooOld, MediaFailure.NoPlayer -> null
}

/** The tries for one picture in a row. One that stays [MediaFailure.Locked] is left alone until it is looked at anew. */
class Retries(private val works: Boolean) {
    var count = 0
        private set
    private var locked = 0

    /** The picture was read: what comes next is a new row. */
    fun worked() {
        count = 0
        locked = 0
    }

    /** [retryPause] after one more try that ended with [why]. */
    fun pause(why: MediaFailure): Long? {
        // The computer was not asked, so it is no try.
        if (why == MediaFailure.Away) return retryPause(why, count, works)
        locked = if (why == MediaFailure.Locked) locked + 1 else 0
        return if (locked >= LOCKED_TRIES) null else retryPause(why, count++, works)
    }
}

/** A file that is read where the player is, so it starts before all of it came. */
interface MediaParts {
    val name: String
    val size: Long

    /** What a server says it is, for one from the web. */
    val mime: String? get() = null

    /** Up to [most] bytes from [offset], and none past the end. It waits while the file cannot be had, and is null when it never can. */
    suspend fun read(offset: Long, most: Int): ByteArray?

    suspend fun close()
}

/** How far a video is on its way to the player. */
sealed interface PlayState {
    /** [size] is 0 until it is known. */
    data class Loading(val read: Long, val size: Long) : PlayState

    sealed interface Playable : PlayState

    /** [source] is a file or an address the player opens. [mime] is there when it says nothing of its kind itself. */
    data class Ready(val source: String, val mime: String? = null) : Playable

    /** Only for a phone that [playsInParts]. */
    class InParts(val parts: MediaParts) : Playable

    data class Failed(val why: MediaFailure) : PlayState
}

/**
 * Fetches media for the transcript. Implementations never throw: null means "show the
 * placeholder". [image] decodes at most [maxPx] on the long edge.
 */
interface MediaLoader {
    suspend fun image(url: String, maxPx: Int): ImageBitmap?

    suspend fun videoInfo(url: String): VideoInfo?

    /** The picture if it is at hand, so a row that is scrolled back to has it in its first frame. */
    fun shown(url: String, maxPx: Int): ImageBitmap? = null

    /** Width over height of a picture seen before, whose place can then be held. */
    fun ratio(url: String): Float? = null

    /** What to draw for [url] from now on. While the agent [works] it ends only when the picture stopped changing. */
    fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> = flow {
        emit(image(url, maxPx)?.let { MediaImageState.Ready(it) } ?: MediaImageState.Failed(MediaFailure.Broken))
    }

    /** What is known of the video at [url] from now on: [videoInfo], asked again as long as it is worth it. */
    fun followVideo(url: String, works: Boolean): Flow<VideoInfo?> = flow {
        val retries = Retries(works)
        while (true) {
            val read = videoInfo(url)
            emit(read)
            delay(read?.failure?.let(retries::pause) ?: break)
        }
    }

    fun play(url: String): Flow<PlayState> = flowOf(PlayState.Ready(url))
}

/** Decodes `data:image/...` URLs in process; anything that needs the network stays null. */
object DataUrlMediaLoader : MediaLoader {
    override suspend fun image(url: String, maxPx: Int): ImageBitmap? {
        val data = parseDataUrl(url)?.takeIf { it.mime.startsWith("image/") } ?: return null
        return withContext(ioDispatcher) { data.bytes()?.let { decodePicture(it, maxPx) } }
    }

    override suspend fun videoInfo(url: String): VideoInfo? = null
}

val LocalMediaLoader = staticCompositionLocalOf<MediaLoader> { DataUrlMediaLoader }

/** The long edge a transcript tile, a lightbox thumbnail and the video poster ask for. */
const val TILE_IMAGE_PX = 1024

/** The long edge the lightbox asks for, so a 4x zoom stays sharp enough. */
const val FULL_IMAGE_PX = 2048

sealed interface MediaImageState {
    /** [ratio] is the picture's own width over height once its first bytes said it. */
    data class Loading(val ratio: Float? = null) : MediaImageState

    data class Ready(val bitmap: ImageBitmap) : MediaImageState

    data class Failed(val why: MediaFailure) : MediaImageState {
        /** It comes by itself, so its place is held as while it loads. */
        val isAway: Boolean get() = why == MediaFailure.Away

        /** It opens in the viewer all the same: to wait for it there, or to save its file. */
        val opens: Boolean get() = isAway || why == MediaFailure.TooManyPixels
    }
}

/**
 * The picture at [url] through [LocalMediaLoader]; a url this client can't fetch fails at once. It is
 * looked at only while the app is in front, and looked at again when the app comes back.
 */
@Composable
fun rememberMediaImage(url: String, maxPx: Int): MediaImageState {
    val loader = LocalMediaLoader.current
    val works = LocalAgentWorks.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var state by remember(url, maxPx, loader) {
        mutableStateOf<MediaImageState>(
            when {
                !isLoadableMediaUrl(url) -> MediaImageState.Failed(MediaFailure.Unreadable)
                else -> loader.shown(url, maxPx)?.let { MediaImageState.Ready(it) } ?: MediaImageState.Loading(loader.ratio(url))
            },
        )
    }
    LaunchedEffect(url, maxPx, loader, works, lifecycle) {
        if (isLoadableMediaUrl(url)) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { loader.follow(url, maxPx, works).collect { state = it } }
    }
    return state
}

/** The poster and duration of [url], or null while loading and when there are none. */
@Composable
fun rememberVideoInfo(url: String): VideoInfo? {
    val loader = LocalMediaLoader.current
    val works = LocalAgentWorks.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var info by remember(url, loader) { mutableStateOf<VideoInfo?>(null) }
    LaunchedEffect(url, loader, works, lifecycle) {
        if (isLoadableMediaUrl(url)) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { loader.followVideo(url, works).collect { info = it } }
    }
    return info
}
