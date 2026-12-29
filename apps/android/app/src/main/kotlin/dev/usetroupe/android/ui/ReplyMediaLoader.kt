package dev.usetroupe.android.ui

import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import dev.usetroupe.android.core.design.decodePicture
import dev.usetroupe.android.core.design.parseDataUrl
import dev.usetroupe.android.core.design.pictureRatio
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.MediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.PlayState
import dev.usetroupe.android.feature.chat.transcript.media.Retries
import dev.usetroupe.android.feature.chat.transcript.media.TILE_IMAGE_PX
import dev.usetroupe.android.feature.chat.transcript.media.VideoInfo
import dev.usetroupe.android.feature.chat.transcript.media.mediaMime
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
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
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

/** The host's own limit for a picture (`media_bytes.rs`), for one from an address or a `data:` url. */
private const val IMAGE_MAX_BYTES = 25L * 1024 * 1024

private const val IMAGE_CACHE_BYTES = 32 * 1024 * 1024
private const val VIDEO_CACHE_ENTRIES = 32

/** An agent that just wrote a picture often writes it again: the file was half done, or it looked at it. */
private const val SECOND_LOOK_MS = 3_000L

/** How often no answer is only a longer wait, before the reader is told. */
private const val QUIET_TRIES = 2

/** Whether a computer can be asked. [Quiet] is a connection that is being made, which the app does not call away yet. */
enum class Reach { Here, Quiet, Away }

/**
 * The one client for reply media, shared by the loader and by save and share. Redirects may not
 * leave https: the app permits cleartext for LAN hosts, and a reply's url is untrusted.
 */
internal val replyMediaHttp: OkHttpClient by lazy {
    OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .followSslRedirects(false)
        .build()
}

/**
 * The app's [MediaLoader]: https images through OkHttp, `data:` images in process, files of the
 * computers through [files], video posters and durations (audio durations too) through
 * [MediaMetadataRetriever]. Decodes are kept in a memory LRU keyed by url and size, those of a
 * computer's file until its bytes change; failures are not cached, so a later attempt retries.
 * [reach] tells whether a computer is there: until it is, nothing is asked and what the phone kept
 * shows. [reconnected] returns when it has a new connection, on which an updated one can answer.
 */
class ReplyMediaLoader(
    private val files: ComputerFiles,
    private val shapes: PictureShapes = PictureShapes(),
    private val reach: (hostId: String) -> Flow<Reach> = { flowOf(Reach.Here) },
    private val reconnected: (suspend (hostId: String) -> Unit)? = null,
) : MediaLoader {
    private data class Key(val url: String, val maxPx: Int)

    private class Decoded(val bitmap: ImageBitmap, val version: Long)

    private val images = object : LruCache<Key, Decoded>(IMAGE_CACHE_BYTES) {
        override fun sizeOf(key: Key, value: Decoded): Int = value.bitmap.asAndroidBitmap().byteCount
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
        if (file != null) return (bytesOf(file) as? ComputerFiles.Answer.Got)?.let { decoded(url, maxPx, it) }
        return shown(url, maxPx) ?: addressed(url, maxPx) {}
    }

    /** [file] as the computer has it, or as the phone kept it while that is not there or the file is being written. */
    private suspend fun bytesOf(file: ComputerFile, onRead: (Long, Long) -> Unit = { _, _ -> }): ComputerFiles.Answer {
        val link = reach(file.hostId)
        if (link.first() != Reach.Here) files.stored(file)?.let { return it }
        // It can go between the two looks.
        if (link.first { it != Reach.Quiet } != Reach.Here) return files.stored(file) ?: ComputerFiles.Answer.Missing(MediaFailure.Away)
        val answer = files.get(file, onRead = onRead)
        return if (answer == ComputerFiles.Answer.Missing(MediaFailure.Locked)) files.stored(file) ?: answer else answer
    }

    override fun follow(url: String, maxPx: Int, works: Boolean): Flow<MediaImageState> {
        val file = ComputerFile.of(url)
        return if (file == null) followAddress(url, maxPx) else followFile(file, maxPx, works)
    }

    /** What an address answers does not change while it is read here, so it is fetched once. */
    private fun followAddress(url: String, maxPx: Int): Flow<MediaImageState> = channelFlow {
        val bitmap = shown(url, maxPx) ?: addressed(url, maxPx) { trySend(MediaImageState.Loading(it)) }
        send(if (bitmap == null) MediaImageState.Failed(MediaFailure.Unreadable) else MediaImageState.Ready(bitmap))
    }

    private fun followFile(file: ComputerFile, maxPx: Int, works: Boolean): Flow<MediaImageState> = channelFlow {
        val url = file.address
        var drawn = shown(url, maxPx)
        drawn?.let { send(MediaImageState.Ready(it)) }
        var said: MediaFailure? = null
        // Beside the reading: what was asked before the connection went has its answer only when it is back.
        val link = launch {
            reach(file.hostId).collect { now ->
                val stored = if (drawn == null && now != Reach.Here) files.stored(file)?.let { decoded(url, maxPx, it) } else null
                when {
                    drawn != null -> Unit
                    stored != null -> {
                        drawn = stored
                        send(MediaImageState.Ready(stored))
                    }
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
                    val bitmap = decoded(url, maxPx, answer)
                    if (bitmap != null) {
                        if (bitmap !== drawn) send(MediaImageState.Ready(bitmap))
                        drawn = bitmap
                        if (!works || looks++ > 0) break
                        retries.worked()
                        delay(SECOND_LOOK_MS)
                        continue
                    }
                    MediaFailure.Broken
                }
            }
            // What it was shows while it is written again.
            if (drawn == null && why == MediaFailure.Locked) {
                files.stored(file)?.let { decoded(url, maxPx, it) }?.let {
                    drawn = it
                    send(MediaImageState.Ready(it))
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

    private suspend fun decoded(url: String, maxPx: Int, got: ComputerFiles.Answer.Got): ImageBitmap? = withContext(Dispatchers.IO) {
        val key = Key(url, maxPx)
        images.get(key)?.takeIf { it.version == got.version }?.let { return@withContext it.bitmap }
        decode(url, maxPx) {
            try {
                got.file.readBytes()
            } catch (_: IOException) {
                null
            }
        }?.also { keep(key, it, got.version) }
    }

    private suspend fun decode(url: String, maxPx: Int, bytes: () -> ByteArray?): ImageBitmap? =
        (if (mediaMime(url) == "image/svg+xml") drawings else photos).withPermit { bytes()?.let { decodePicture(it, maxPx) } }

    private suspend fun addressed(url: String, maxPx: Int, onRatio: (Float) -> Unit): ImageBitmap? {
        val data = parseDataUrl(url)
        val bitmap = withContext(Dispatchers.IO) {
            when {
                data == null -> fetchImage(url, onRatio)?.let { bytes -> decode(url, maxPx) { bytes } }
                data.mime.startsWith("image/") -> decode(url, maxPx) { data.bytes() }
                else -> null
            }
        }
        return bitmap?.also { keep(Key(url, maxPx), it, version = 0) }
    }

    private fun keep(key: Key, bitmap: ImageBitmap, version: Long) {
        images.put(key, Decoded(bitmap, version))
        shapes[key.url] = bitmap.width.toFloat() / bitmap.height
    }

    private fun fetchImage(url: String, onRatio: (Float) -> Unit): ByteArray? = openMediaSource(replyMediaHttp, url)?.use { source ->
        if (source.length > IMAGE_MAX_BYTES) return null
        readCapped(source.stream, IMAGE_MAX_BYTES) { head -> pictureRatio(head)?.let(onRatio) }
    }

    /** What the computer says of one of its files; for the copy on the phone see [followVideo]. */
    override suspend fun videoInfo(url: String): VideoInfo? {
        val file = ComputerFile.of(url)
            ?: return videos.get(url) ?: withContext(Dispatchers.IO) { retrieve(url, null) }?.also { videos.put(url, it) }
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
            val copy = withContext(Dispatchers.IO) { files.kept(file) }
            if (copy != null) {
                emit(withContext(Dispatchers.IO) { retrieve(url, copy) })
                val retries = Retries(works)
                while (true) {
                    reach(file.hostId).first { it == Reach.Here }
                    val missing = files.look(file) as? ComputerFiles.Look.Missing ?: break
                    delay(retries.pause(missing.why) ?: break)
                }
                // It stands also when its file is gone.
                if (withContext(Dispatchers.IO) { files.kept(file) } != null) return@flow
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
                ?.let { PlayState.Ready(it.path) } ?: PlayState.Failed(MediaFailure.Broken)
            else -> PlayState.Ready(url.trim())
        }
        send(state)
    }

    /** How the reading of [file] ends. One of a computer that is away is read once that is back. */
    private suspend fun ProducerScope<PlayState>.fetched(file: ComputerFile): PlayState {
        while (true) {
            send(PlayState.Loading(0, 0))
            when (val answer = bytesOf(file) { read, size -> trySend(PlayState.Loading(read, size)) }) {
                is ComputerFiles.Answer.Got -> return PlayState.Ready(answer.file.path)
                is ComputerFiles.Answer.Missing -> if (answer.why != MediaFailure.Away) return PlayState.Failed(answer.why)
            }
            send(PlayState.Failed(MediaFailure.Away))
            reach(file.hostId).first { it == Reach.Here }
        }
    }

    /** The bytes behind [url] for save and share; null when they cannot be had. Close it. */
    internal suspend fun open(url: String): MediaSource? {
        val file = ComputerFile.of(url) ?: return withContext(Dispatchers.IO) { openMediaSource(replyMediaHttp, url) }
        val got = bytesOf(file) as? ComputerFiles.Answer.Got ?: return null
        return try {
            MediaSource(mediaMime(url), got.file.length(), got.file.inputStream(), null)
        } catch (_: IOException) {
            null
        }
    }

    private fun retrieve(url: String, kept: File?): VideoInfo? {
        val data = if (kept == null) parseDataUrl(url) else null
        val trimmed = url.trim()
        if (kept == null && data == null && !trimmed.startsWith("https://", ignoreCase = true)) return null
        val retriever = MediaMetadataRetriever()
        return try {
            when {
                kept != null -> retriever.setDataSource(kept.path)
                data != null -> retriever.setDataSource(BytesDataSource(data.bytes() ?: return null))
                else -> retriever.setDataSource(trimmed, emptyMap())
            }
            val duration = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()
            val frame = retriever.getFrameAtTime(0)?.let(::scaleToTile)?.asImageBitmap()
            if (duration == null && frame == null) null else VideoInfo(frame, duration)
        } catch (_: RuntimeException) {
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun scaleToTile(frame: Bitmap): Bitmap {
        val longEdge = maxOf(frame.width, frame.height)
        if (longEdge <= TILE_IMAGE_PX) return frame
        val ratio = TILE_IMAGE_PX.toFloat() / longEdge
        val scaled = Bitmap.createScaledBitmap(frame, (frame.width * ratio).toInt().coerceAtLeast(1), (frame.height * ratio).toInt().coerceAtLeast(1), true)
        if (scaled !== frame) frame.recycle()
        return scaled
    }
}

/** The loader of the computers [sessions] reaches. Android makes `java.io.tmpdir` the app's own cache folder. */
fun replyMediaLoader(sessions: SessionPort): ReplyMediaLoader {
    val cache = System.getProperty("java.io.tmpdir").orEmpty()
    return ReplyMediaLoader(
        ComputerFiles(File(cache, "computer-media")) { host -> sessions.workspace.value?.takeIf { it.hostId == host }?.media },
        PictureShapes(File(cache, "picture-shapes")),
        reach = sessions::reach,
        reconnected = { host -> sessions.links.map { it[host] is LinkState.Connected }.dropWhile { it }.first { it } },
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

/** A `data:` payload for [MediaMetadataRetriever], which can't read a data URL itself. */
private class BytesDataSource(private val bytes: ByteArray) : MediaDataSource() {
    override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
        if (position >= bytes.size) return -1
        val count = minOf(size.toLong(), bytes.size - position).toInt()
        System.arraycopy(bytes, position.toInt(), buffer, offset, count)
        return count
    }

    override fun getSize(): Long = bytes.size.toLong()

    override fun close() = Unit
}

/** An open reply media body: its declared mime and length (-1 when unknown). Close it. */
internal class MediaSource(val mime: String?, val length: Long, val stream: InputStream, private val response: Response?) : Closeable {
    override fun close() {
        stream.close()
        response?.close()
    }
}

/**
 * Opens a `data:` or https url; null for any other url, a failed request or a non-2xx answer.
 * Blocking: call it on [Dispatchers.IO].
 */
internal fun openMediaSource(http: OkHttpClient, url: String): MediaSource? {
    val data = parseDataUrl(url)
    if (data != null) {
        val bytes = data.bytes() ?: return null
        return MediaSource(data.mime.ifEmpty { null }, bytes.size.toLong(), ByteArrayInputStream(bytes), null)
    }
    val trimmed = url.trim()
    if (!trimmed.startsWith("https://", ignoreCase = true)) return null
    val request = try {
        Request.Builder().url(trimmed).build()
    } catch (_: IllegalArgumentException) {
        return null
    }
    val response = try {
        http.newCall(request).execute()
    } catch (_: IOException) {
        return null
    }
    if (!response.isSuccessful) {
        response.close()
        return null
    }
    val body = response.body
    val mime = body.contentType()?.let { "${it.type}/${it.subtype}" }
    return MediaSource(mime, body.contentLength(), body.byteStream(), response)
}

/** Reads [input] whole, or null once it passes [cap] bytes. [onHead] gets its first bytes when they are there. */
internal fun readCapped(input: InputStream, cap: Long, onHead: (ByteArray) -> Unit = {}): ByteArray? {
    val out = ByteArrayOutputStream()
    val head = object : OutputStream() {
        private var told = false

        override fun write(b: Int) = out.write(b)

        override fun write(b: ByteArray, off: Int, len: Int) {
            out.write(b, off, len)
            if (told || out.size() < HEAD_BYTES) return
            told = true
            onHead(out.toByteArray())
        }
    }
    return if (copyCapped(input, head, cap)) out.toByteArray() else null
}

/** Enough for the size of nearly every picture, past the notes a camera puts first. */
private const val HEAD_BYTES = 64 * 1024

/** Copies [input] into [out]; false once it passes [cap] bytes or the read fails. */
internal fun copyCapped(input: InputStream, out: OutputStream, cap: Long): Boolean {
    val buffer = ByteArray(64 * 1024)
    var total = 0L
    return try {
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > cap) return false
            out.write(buffer, 0, read)
        }
        true
    } catch (_: IOException) {
        false
    }
}
