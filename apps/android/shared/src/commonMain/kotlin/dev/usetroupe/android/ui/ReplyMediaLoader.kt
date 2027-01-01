package dev.usetroupe.android.ui

import androidx.collection.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.ImageBitmapConfig
import dev.usetroupe.android.core.design.decodePicture
import dev.usetroupe.android.core.design.isTooLargeToUnpack
import dev.usetroupe.android.core.design.parseDataUrl
import dev.usetroupe.android.core.design.pictureRatio
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.MediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.PlayState
import dev.usetroupe.android.feature.chat.transcript.media.Retries
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.feature.chat.transcript.media.mediaMime
import dev.usetroupe.android.feature.chat.transcript.media.playsInParts
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.platform.disk
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.platform.length
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.channels.ProducerScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import okio.Buffer
import okio.FileSystem
import okio.IOException
import okio.Path
import okio.buffer
import okio.use

/** The host's own limit for a picture (`media_bytes.rs`), for one from an address or a `data:` url. */
internal const val IMAGE_MAX_BYTES = 25L * 1024 * 1024

private const val IMAGE_CACHE_BYTES = 32 * 1024 * 1024
private const val VIDEO_CACHE_ENTRIES = 32

/** An agent that just wrote a picture often writes it again: the file was half done, or it looked at it. */
private const val SECOND_LOOK_MS = 3_000L

/** How often no answer is only a longer wait, before the reader is told. */
private const val QUIET_TRIES = 2

/** Whether a computer can be asked. [Quiet] is a connection that is being made, which the app does not call away yet. */
enum class Reach { Here, Quiet, Away }

/**
 * The app's [MediaLoader]: https images through [web], `data:` images in process, files of the
 * computers through [files], video posters and durations (audio durations too) through
 * [videoReader]. Decodes are kept in a memory LRU keyed by url and size, those of a
 * computer's file until its bytes change; failures are not cached, so a later attempt retries.
 * [reach] tells whether a computer is there: until it is, nothing is asked and what the phone kept
 * shows. [reconnected] returns when it has a new connection, on which an updated one can answer.
 * With [inParts] a video of a computer goes to the player as it comes, else once it is whole.
 */
class ReplyMediaLoader(
    private val files: ComputerFiles,
    private val shapes: PictureShapes = PictureShapes(),
    private val reach: (hostId: String) -> Flow<Reach> = { flowOf(Reach.Here) },
    private val reconnected: (suspend (hostId: String) -> Unit)? = null,
    private val web: WebMedia,
    private val videoReader: VideoReader,
    private val inParts: Boolean = playsInParts,
) : MediaLoader {
    private data class Key(val url: String, val maxPx: Int)

    private class Decoded(val bitmap: ImageBitmap, val version: Long)

    private val images = object : LruCache<Key, Decoded>(IMAGE_CACHE_BYTES) {
        override fun sizeOf(key: Key, value: Decoded): Int = value.bitmap.run { width * height * if (config == ImageBitmapConfig.F16) 8 else 4 }
    }
    private val videos = LruCache<String, VideoInfo>(VIDEO_CACHE_ENTRIES)

    /** Two at a time, since one can take 25 MB before it is sampled down. */
    private val photos = Semaphore(2)

    /** Their own places: a drawing that repeats itself can take forever, and photos must not wait for it. */
    private val drawings = Semaphore(2)

    /** Forgets what came from every other computer than [hostIds]; to be called at the start of the app and when one goes. */
    suspend fun keepOnly(hostIds: Collection<String>) {
        images.snapshot().keys.forEach { key -> if (ComputerFile.of(key.url)?.let { it.hostId !in hostIds } == true) images.remove(key) }
        files.keepOnly(hostIds)
    }

    override fun shown(url: String, maxPx: Int): ImageBitmap? = images.get(Key(url, maxPx))?.bitmap

    override fun ratio(url: String): Float? = shapes[url]

    override suspend fun image(url: String, maxPx: Int): ImageBitmap? {
        val file = ComputerFile.of(url)
        if (file != null) return (bytesOf(file) as? ComputerFiles.Answer.Got)?.let { decoded(url, maxPx, it).picture }
        return shown(url, maxPx) ?: addressed(url, maxPx) {}.picture
    }

    /** [file] as the computer has it, or as the phone kept it while that is not there or the file is being written. */
    private suspend fun bytesOf(file: ComputerFile, onRead: (Long, Long) -> Unit = { _, _ -> }): ComputerFiles.Answer {
        withoutComputer(file)?.let { return it }
        val answer = files.get(file, onRead = onRead)
        return if (answer == ComputerFiles.Answer.Missing(MediaFailure.Locked)) files.stored(file) ?: answer else answer
    }

    /** What there is of [file] while its computer cannot be asked, or null when it can. */
    private suspend fun withoutComputer(file: ComputerFile): ComputerFiles.Answer? {
        val link = reach(file.hostId)
        if (link.first() != Reach.Here) files.stored(file)?.let { return it }
        // It can go between the two looks.
        if (link.first { it != Reach.Quiet } == Reach.Here) return null
        return files.stored(file) ?: ComputerFiles.Answer.Missing(MediaFailure.Away)
    }

    override fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> {
        val file = ComputerFile.of(url)
        return if (file == null) followAddress(url, maxPx) else followFile(file, maxPx, works)
    }

    /** What an address answers does not change while it is read here, so it is fetched once. */
    private fun followAddress(url: String, maxPx: Int): Flow<MediaImageState> = channelFlow {
        send(shown(url, maxPx)?.let { MediaImageState.Ready(it) } ?: addressed(url, maxPx) { trySend(MediaImageState.Loading(it)) })
    }

    private fun followFile(file: ComputerFile, maxPx: Int, works: Boolean): Flow<MediaImageState> = channelFlow {
        val url = file.address
        // What the phone has shows at once. The computer is asked below whether it has the same.
        val kept = shown(url, maxPx)?.let { MediaImageState.Ready(it) } ?: files.stored(file)?.let { decoded(url, maxPx, it) }
        var drawn = kept?.picture
        var said = (kept as? MediaImageState.Failed)?.why?.takeIf { it == MediaFailure.TooManyPixels }
        if (kept != null && (drawn != null || said != null)) send(kept)
        // Beside the reading: what was asked before the connection went has its answer only when it is back.
        val link = launch {
            reach(file.hostId).collect { now ->
                when {
                    drawn != null -> Unit
                    now == Reach.Away && (said == null || said == MediaFailure.NoAnswer) -> {
                        said = MediaFailure.Away
                        send(MediaImageState.Failed(MediaFailure.Away))
                    }
                    now == Reach.Here && said == MediaFailure.Away -> {
                        said = null
                        send(MediaImageState.Loading(shapes[url]))
                    }
                }
            }
        }
        val retries = Retries(works)
        var looks = 0
        while (true) {
            reach(file.hostId).first { it == Reach.Here }
            val answer = files.get(file, onStart = { head ->
                pictureRatio(head)?.let {
                    shapes[url] = it
                    if (drawn == null) trySend(MediaImageState.Loading(it))
                }
            })
            val why = when (answer) {
                is ComputerFiles.Answer.Missing -> answer.why
                is ComputerFiles.Answer.Got -> {
                    val now = decoded(url, maxPx, answer)
                    if (now is MediaImageState.Ready) {
                        if (now.bitmap !== drawn) send(now)
                        drawn = now.bitmap
                    }
                    when {
                        now is MediaImageState.Failed -> now.why
                        !answer.compared -> MediaFailure.NoAnswer
                        !works || looks++ > 0 -> break
                        else -> {
                            retries.worked()
                            delay(SECOND_LOOK_MS)
                            continue
                        }
                    }
                }
            }
            // A picture that was here stays, also when the agent has tidied its file away.
            if (drawn == null && (why != MediaFailure.NoAnswer || retries.count >= QUIET_TRIES)) {
                said = why
                send(MediaImageState.Failed(why))
            }
            if (why == MediaFailure.HostTooOld && reconnected != null) {
                reconnected.invoke(file.hostId)
                continue
            }
            delay(retries.pause(why) ?: break)
        }
        link.cancel()
    }

    private suspend fun decoded(url: String, maxPx: Int, got: ComputerFiles.Answer.Got): MediaImageState = withContext(ioDispatcher) {
        val key = Key(url, maxPx)
        images.get(key)?.takeIf { it.version == got.version }?.let { return@withContext MediaImageState.Ready(it.bitmap) }
        decode(url, maxPx) {
            try {
                disk.read(got.file) { readByteArray() }
            } catch (_: IOException) {
                null
            }
        }.also { state -> state.picture?.let { keep(key, it, got.version) } }
    }

    private suspend fun decode(url: String, maxPx: Int, bytes: () -> ByteArray?): MediaImageState =
        (if (mediaMime(url) == "image/svg+xml") drawings else photos).withPermit {
            val file = bytes()
            val bitmap = file?.let { decodePicture(it, maxPx) }
            when {
                bitmap != null -> MediaImageState.Ready(bitmap)
                file != null && isTooLargeToUnpack(file) -> MediaImageState.Failed(MediaFailure.TooManyPixels)
                else -> MediaImageState.Failed(MediaFailure.Broken)
            }
        }

    private suspend fun addressed(url: String, maxPx: Int, onRatio: (Float) -> Unit): MediaImageState {
        val data = parseDataUrl(url)
        val state = withContext(ioDispatcher) {
            when {
                data == null -> fetchImage(url, onRatio)?.let { bytes -> decode(url, maxPx) { bytes } }
                data.mime.startsWith("image/") -> decode(url, maxPx) { data.bytes() }
                else -> null
            }
        }
        state?.picture?.let { keep(Key(url, maxPx), it, version = 0) }
        return state ?: MediaImageState.Failed(MediaFailure.Unreadable)
    }

    private fun keep(key: Key, bitmap: ImageBitmap, version: Long) {
        images.put(key, Decoded(bitmap, version))
        shapes[key.url] = bitmap.width.toFloat() / bitmap.height
    }

    private suspend fun fetchImage(url: String, onRatio: (Float) -> Unit): ByteArray? = lend(url, IMAGE_MAX_BYTES) { image ->
        if (image.length > IMAGE_MAX_BYTES) null else readCapped(image.source, IMAGE_MAX_BYTES) { head -> pictureRatio(head)?.let(onRatio) }
    }

    /** Lends the bytes of a `data:` or https url; null for any other. */
    private suspend fun <T : Any> lend(url: String, most: Long, use: suspend (MediaSource) -> T?): T? {
        val data = parseDataUrl(url) ?: return httpsUrl(url)?.let { web.read(it, most, use) }
        val bytes = data.bytes() ?: return null
        return use(MediaSource(data.mime.ifEmpty { null }, bytes.size.toLong(), Buffer().write(bytes)))
    }

    /** What the computer says of one of its files; for the copy on the phone see [followVideo]. */
    override suspend fun videoInfo(url: String): VideoInfo? {
        val file = ComputerFile.of(url)
            ?: return videos.get(url) ?: withContext(ioDispatcher) { look(url, null) }?.also { videos.put(url, it) }
        if (reach(file.hostId).first { it != Reach.Quiet } == Reach.Away) return VideoInfo(null, null, failure = MediaFailure.Away)
        return when (val look = files.look(file)) {
            is ComputerFiles.Look.There -> VideoInfo(null, null, sizeBytes = look.size)
            is ComputerFiles.Look.Missing -> VideoInfo(null, null, failure = look.why)
        }
    }

    /** The first frame of the copy on the phone shows at once, and goes when the computer has another video there by now. */
    override fun followVideo(url: String, works: Boolean): Flow<VideoInfo?> {
        val asked = super.followVideo(url, works)
        val file = ComputerFile.of(url) ?: return asked
        return flow {
            // Not in [videos]: it can be written again, and its first frame is cheap to read from the phone.
            val copy = withContext(ioDispatcher) { files.kept(file) }
            if (copy != null) {
                emit(withContext(ioDispatcher) { look(url, copy) })
                val retries = Retries(works)
                while (true) {
                    reach(file.hostId).first { it == Reach.Here }
                    val missing = files.look(file) as? ComputerFiles.Look.Missing ?: break
                    delay(retries.pause(missing.why) ?: break)
                }
                // It stands also when its file is gone.
                if (withContext(ioDispatcher) { files.kept(file) } != null) return@flow
            }
            emitAll(asked)
        }
    }

    override fun play(url: String): Flow<PlayState> = channelFlow {
        val file = ComputerFile.of(url)
        val data = parseDataUrl(url)
        val state = when {
            file != null -> fetched(file)
            data != null -> files.own(url, data.mime.substringAfter('/')) { data.bytes() }
                ?.let { PlayState.Ready(it.toString(), data.mime) } ?: PlayState.Failed(MediaFailure.Broken)
            !inParts -> PlayState.Ready(url.trim())
            else -> httpsUrl(url)?.let { web.open(it, whole = true) }?.let { PlayState.InParts(it) } ?: PlayState.Failed(MediaFailure.Unreadable)
        }
        send(state)
    }

    /** How the reading of [file] ends. One of a computer that is away is read once that is back. */
    private suspend fun ProducerScope<PlayState>.fetched(file: ComputerFile): PlayState {
        while (true) {
            send(PlayState.Loading(0, 0))
            val end = if (inParts) opened(file) else played(bytesOf(file) { read, size -> trySend(PlayState.Loading(read, size)) })
            if (end != PlayState.Failed(MediaFailure.Away)) return end
            send(end)
            reach(file.hostId).first { it == Reach.Here }
        }
    }

    private fun played(answer: ComputerFiles.Answer): PlayState = when (answer) {
        is ComputerFiles.Answer.Got -> PlayState.Ready(answer.file.toString())
        is ComputerFiles.Answer.Missing -> PlayState.Failed(answer.why)
    }

    private suspend fun opened(file: ComputerFile): PlayState {
        withoutComputer(file)?.let { return played(it) }
        return when (val open = files.open(file) { reach(file.hostId).first { it == Reach.Here } }) {
            is ComputerFiles.Opened.Whole -> played(open.answer)
            is ComputerFiles.Opened.InParts -> PlayState.InParts(open.parts)
        }
    }

    /** Lends [use] the bytes behind [url] for save and share, and closes them; null when they cannot be had. */
    suspend fun <T : Any> read(url: String, use: suspend (MediaSource) -> T?): T? = withContext(ioDispatcher) {
        val file = ComputerFile.of(url) ?: return@withContext lend(url, EXPORT_MAX_BYTES, use)
        val got = bytesOf(file) as? ComputerFiles.Answer.Got ?: return@withContext null
        val copy = try {
            disk.source(got.file).buffer()
        } catch (_: IOException) {
            return@withContext null
        }
        copy.use { use(MediaSource(mediaMime(url), got.file.length(), it)) }
    }

    /** The video at [url], or its copy on the phone. */
    private suspend fun look(url: String, kept: Path?): VideoInfo? {
        if (kept != null) return videoReader.ofFile(kept)
        val data = parseDataUrl(url)
        if (data != null) return data.bytes()?.let { videoReader.ofBytes(it, data.mime) }
        return httpsUrl(url)?.let { videoReader.ofAddress(it) }
    }
}

private val MediaImageState.picture: ImageBitmap? get() = (this as? MediaImageState.Ready)?.bitmap

private fun httpsUrl(url: String): String? = url.trim().takeIf { it.startsWith("https://", ignoreCase = true) }

/** The loader of the computers [sessions] reaches. The system's temporary folder is the app's own cache folder on a phone. */
fun replyMediaLoader(sessions: SessionPort, web: WebMedia, videoReader: VideoReader): ReplyMediaLoader {
    val cache = FileSystem.SYSTEM_TEMPORARY_DIRECTORY
    return ReplyMediaLoader(
        ComputerFiles(cache / "computer-media") { host -> sessions.workspace.value?.takeIf { it.hostId == host }?.media },
        PictureShapes(cache / "picture-shapes"),
        reach = sessions::reach,
        reconnected = { host -> sessions.links.map { it[host] is LinkState.Connected }.dropWhile { it }.first { it } },
        web = web,
        videoReader = videoReader,
    )
}

/** A drop of the shown computer counts from the moment the header says it. */
private fun SessionPort.reach(hostId: String): Flow<Reach> = combine(links, activeHostId, shownLink) { links, shown, drop ->
    when (links[hostId]) {
        is LinkState.Connected -> Reach.Here
        null, LinkState.Connecting -> Reach.Quiet
        is LinkState.Reconnecting -> if (shown != hostId || drop.stage == null || drop.stage == ReconnectEscalation.Stage.Quiet) Reach.Quiet else Reach.Away
        LinkState.Offline, LinkState.PolicyOff, is LinkState.Pending, is LinkState.NeedsPairing, is LinkState.Refused -> Reach.Away
    }
}.distinctUntilChanged()
