package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.MediaApi
import dev.usetroupe.android.core.data.workspace.MediaRead
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.model.platform.sha256Hex
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.platform.children
import dev.usetroupe.android.platform.disk
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.platform.isFile
import dev.usetroupe.android.platform.length
import dev.usetroupe.android.platform.remove
import dev.usetroupe.android.platform.setLastModified
import kotlin.concurrent.Volatile
import kotlin.time.TimeSource
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.updateAndGet
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import okio.FileHandle
import okio.IOException
import okio.Path
import okio.buffer
import okio.use

/**
 * One read. The socket carries it as one frame, and only a whole frame shows that the link lives
 * (`WsTiming`): a slow phone link still has to finish it in time, and the chat's words wait behind it.
 */
private const val WINDOW_BYTES = 128 * 1024

/** The end of a file, which with its length tells whether it was written again. */
private const val TAIL_BYTES = 4 * 1024

/** Two rows that draw the same file ask the computer once. */
private const val CHECKED_FOR_NANOS = 2_000_000_000L

private const val KEPT_BYTES = 200L * 1024 * 1024

/** The ending of a file that is still being read. */
private const val PART = ".part"

/** How the names of the app's own files start. */
private const val OWN = "own-"

/** How often a file that changes while it is read is started again. */
private const val READS = 3

/** A computer that is connected can still be busy. */
private const val ASK_AGAIN_MS = 1_000L

/**
 * Pictures and videos of the computers, read through [api] and kept as files in [folder], also
 * for the next start of the app. The host sends no date with a file, so a kept one is compared by its
 * length and its last bytes each time it is asked for. [api] is null for a computer that is not on screen.
 */
class ComputerFiles(
    private val folder: Path,
    private val keptBytes: Long = KEPT_BYTES,
    private val nanos: () -> Long = monotonicNanos(),
    private val api: (hostId: String) -> MediaApi?,
) {
    sealed interface Answer {
        /** [version] is another one each time the file's bytes changed. Without [compared] the computer can have others by now. */
        data class Got(val file: Path, val version: Long, val compared: Boolean = true) : Answer

        data class Missing(val why: MediaFailure) : Answer
    }

    sealed interface Look {
        data class There(val size: Long) : Look

        data class Missing(val why: MediaFailure) : Look
    }

    sealed interface Opened {
        class Whole(val answer: Answer) : Opened

        class InParts(val parts: MediaParts) : Opened
    }

    /** [checkedAt] is null for one of an earlier run. [outdated]: the computer had another file there at the last [look]. */
    private class Kept(val version: Long, val checkedAt: Long?, val outdated: Boolean = false)

    private val locks = MutableStateFlow(emptyMap<String, Mutex>())
    private val kept = MutableStateFlow(emptyMap<String, Kept>())

    /** Two at a time for each computer: the chat's own messages use the same connection. */
    private val slots = MutableStateFlow(emptyMap<String, Semaphore>())

    private val tidying = Mutex()
    private var tidied = false

    /** The computers this phone knows, as [mark]s; null until they are read. */
    @Volatile
    private var saved: Set<String>? = null

    /** Forgets the files of every other computer. */
    suspend fun keepOnly(hostIds: Collection<String>) = withContext(ioDispatcher) {
        val marks = hostIds.mapTo(HashSet(), ::mark)
        saved = marks
        prepare()
        // A read on its way loses its part here too, and ends without a file.
        folder.children().filterNot { it.name.substringBefore('-') in marks }.forEach(Path::remove)
    }

    /** An earlier run may have ended in the middle of a file; its whole ones stay. */
    private suspend fun prepare(): Unit = tidying.withLock {
        try {
            disk.createDirectories(folder)
        } catch (_: IOException) {
            // Then no file can be kept either, and whoever asked for one hears it.
        }
        if (tidied) return
        tidied = true
        folder.children().filter { it.name.endsWith(PART) || it.name.startsWith(OWN) }.forEach(Path::remove)
    }

    /** The bytes of [file] as the computer has them now. [onStart] gets the first of them when they had to be read, [onRead] how far it is. */
    suspend fun get(
        file: ComputerFile,
        onStart: (head: ByteArray) -> Unit = {},
        onRead: (read: Long, size: Long) -> Unit = { _, _ -> },
    ): Answer = withContext(ioDispatcher) {
        if (saved?.contains(mark(file.hostId)) == false) return@withContext Answer.Missing(MediaFailure.NoAnswer)
        prepare()
        val name = nameOf(file)
        locks.getOrPut(name) { Mutex() }.withLock {
            try {
                val target = folder / name
                (if (target.length() > 0) keptOr(file, target) else null) ?: read(file, target, onStart, onRead)
            } catch (_: IOException) {
                Answer.Missing(MediaFailure.Unreadable)
            }
        }
    }

    /** [file] for a player that reads it where it is, unless the phone has it. [back] returns once its computer can be asked again. */
    suspend fun open(file: ComputerFile, back: suspend () -> Unit): Opened = withContext(ioDispatcher) {
        if (saved?.contains(mark(file.hostId)) == false) return@withContext Opened.Whole(Answer.Missing(MediaFailure.NoAnswer))
        prepare()
        val name = nameOf(file)
        locks.getOrPut(name) { Mutex() }.withLock {
            val target = folder / name
            val copy = try {
                if (target.length() > 0) keptOr(file, target) else null
            } catch (_: IOException) {
                Answer.Missing(MediaFailure.Unreadable)
            }
            if (copy != null) return@withLock Opened.Whole(copy)
            when (val start = window(file, 0, WINDOW_BYTES)) {
                is MediaRead.Window -> when {
                    start.size == 0L -> Opened.Whole(Answer.Missing(MediaFailure.Broken))
                    start.size > keptBytes -> Opened.Whole(Answer.Missing(MediaFailure.TooLarge(start.size, keptBytes)))
                    else -> Opened.InParts(Parts(file, target, start, back))
                }
                else -> Opened.Whole(Answer.Missing(failureOf(start)))
            }
        }
    }

    /** Keeps what it read, so going back asks nobody, and [target] once all of it came. Its first bytes are [start]. */
    private inner class Parts(private val file: ComputerFile, private val target: Path, start: MediaRead.Window, private val back: suspend () -> Unit) : MediaParts {
        override val name = file.name
        override val size = start.size

        private val part = folder / "${target.name}-${nanos()}$PART"
        private val turn = Mutex()
        private val came = BooleanArray(((size + WINDOW_BYTES - 1) / WINDOW_BYTES).toInt())
        private var unread: MediaRead.Window? = start
        private var open: FileHandle? = null
        private var closed = false

        override suspend fun read(offset: Long, most: Int): ByteArray? = withContext(ioDispatcher) {
            turn.withLock {
                if (offset >= size || most <= 0) return@withLock ByteArray(0)
                val nth = (offset / WINDOW_BYTES).toInt()
                val until = minOf(size, (nth + 1L) * WINDOW_BYTES, offset + most)
                try {
                    if (!closed && fetched(nth)) bytes(offset, (until - offset).toInt()) else null
                } catch (_: IOException) {
                    null
                }
            }
        }

        private fun bytes(offset: Long, count: Int): ByteArray? {
            val bytes = ByteArray(count)
            var read = 0
            while (read < count) read += handle().read(offset + read, bytes, read, count - read).takeIf { it > 0 } ?: return null
            return bytes
        }

        private suspend fun fetched(nth: Int): Boolean {
            unread?.let(::keep)
            unread = null
            while (!came[nth]) {
                val read = window(file, nth.toLong() * WINDOW_BYTES, WINDOW_BYTES)
                when {
                    read == MediaRead.Unreachable -> {
                        delay(ASK_AGAIN_MS)
                        back()
                    }
                    // Another size is another file.
                    read !is MediaRead.Window || read.size != size || read.bytes.isEmpty() -> return false
                    else -> {
                        keep(read)
                        return came[nth]
                    }
                }
            }
            return true
        }

        private fun keep(read: MediaRead.Window) {
            handle().write(read.offset, read.bytes, 0, read.bytes.size)
            val end = read.offset + read.bytes.size
            var nth = ((read.offset + WINDOW_BYTES - 1) / WINDOW_BYTES).toInt()
            while (nth < came.size && minOf(size, (nth + 1L) * WINDOW_BYTES) <= end) came[nth++] = true
            if (came.all { it }) whole()
        }

        /** The open file stays the same one under its new name. */
        private fun whole() {
            handle().flush()
            disk.atomicMove(part, target)
            kept.update { it + (target.name to Kept(versionOf(target) + 1, nanos())) }
            trim(target)
        }

        private fun handle(): FileHandle = open ?: disk.openReadWrite(part).also { open = it }

        override suspend fun close() = withContext(ioDispatcher) {
            turn.withLock {
                closed = true
                open?.close()
                open = null
                part.remove()
            }
        }
    }

    /** The kept bytes of [file], without a look at the computer. None when a [look] saw that it has another file there by now. */
    fun kept(file: ComputerFile): Path? = (folder / nameOf(file)).takeIf { it.length() > 0 && kept.value[it.name]?.outdated != true }

    /** [kept] as an answer, for a computer that is away. It counts as used, so it stays when others make room. */
    suspend fun stored(file: ComputerFile): Answer.Got? = withContext(ioDispatcher) {
        kept(file)?.let { target ->
            target.setLastModified(epochMillis())
            Answer.Got(target, versionOf(target), compared = false)
        }
    }

    /** 0 for a file of an earlier run. */
    private fun versionOf(target: Path): Long = kept.value[target.name]?.version ?: 0

    /** A file of the app's own next to the kept ones, for a player that takes no `data:` url. */
    suspend fun own(key: String, ending: String, bytes: () -> ByteArray?): Path? = withContext(ioDispatcher) {
        prepare()
        val file = folder / "$OWN${hash(key)}.${plain(ending)}"
        try {
            if (!file.isFile()) {
                val whole = bytes() ?: return@withContext null
                disk.write(file) { write(whole) }
            }
            file
        } catch (_: IOException) {
            null
        }
    }

    /** Whether [file] is there and how big it is, for one byte of it. */
    suspend fun look(file: ComputerFile): Look = when (val read = window(file, 0, 1)) {
        is MediaRead.Window -> if (read.size > 0) Look.There(read.size).also { compare(file, it.size) } else Look.Missing(MediaFailure.Broken)
        else -> Look.Missing(failureOf(read))
    }

    /** Two files of one length to the byte count as the same one here; [keptOr] looks closer. */
    private suspend fun compare(file: ComputerFile, size: Long) = withContext(ioDispatcher) {
        val target = folder / nameOf(file)
        val length = target.length()
        if (length > 0) {
            kept.update {
                val seen = it[target.name]
                it + (target.name to Kept(seen?.version ?: 0, seen?.checkedAt, outdated = length != size))
            }
        }
    }

    /** The answer for the kept [target], or null when it has to be read again. */
    private suspend fun keptOr(file: ComputerFile, target: Path): Answer? {
        val seen = kept.value[target.name]
        val outdated = seen?.outdated == true
        val got = Answer.Got(target, versionOf(target))
        if (seen?.checkedAt != null && !outdated && nanos() - seen.checkedAt < CHECKED_FOR_NANOS) return got
        val length = target.length()
        val tail = minOf(length, TAIL_BYTES.toLong()).toInt()
        return when (val now = window(file, length - tail, tail)) {
            // A computer that knows no windows sends the whole file, which ends alike.
            is MediaRead.Window -> if (now.size == length && now.bytes.takeLastBytes(tail).contentEquals(target.tail(tail))) {
                kept.update { it + (target.name to Kept(got.version, nanos())) }
                target.setLastModified(epochMillis())
                got
            } else {
                null
            }
            // What it was is better than nothing while the computer is away.
            MediaRead.Unreachable -> got.copy(compared = false).takeUnless { outdated }
            // It is being written again.
            MediaRead.Locked -> Answer.Missing(failureOf(now))
            else -> {
                target.remove()
                Answer.Missing(failureOf(now))
            }
        }
    }

    private suspend fun read(file: ComputerFile, target: Path, onStart: (ByteArray) -> Unit, onRead: (Long, Long) -> Unit): Answer {
        val part = folder / "${target.name}$PART"
        try {
            repeat(READS) {
                when (val end = readOnce(file, part, onStart, onRead)) {
                    End.Changed -> Unit
                    End.Whole -> {
                        disk.atomicMove(part, target)
                        val version = versionOf(target) + 1
                        kept.update { it + (target.name to Kept(version, nanos())) }
                        trim(target)
                        return Answer.Got(target, version)
                    }
                    is End.Failed -> return Answer.Missing(end.why)
                }
            }
            return Answer.Missing(MediaFailure.Broken)
        } finally {
            part.remove()
        }
    }

    private sealed interface End {
        data object Whole : End

        /** Its length changed on the way: the parts are of two files. */
        data object Changed : End

        data class Failed(val why: MediaFailure) : End
    }

    private suspend fun readOnce(file: ComputerFile, part: Path, onStart: (ByteArray) -> Unit, onRead: (Long, Long) -> Unit): End {
        var offset = 0L
        var size = -1L
        disk.openReadWrite(part).use { out ->
            // What a try before this one left.
            out.resize(0)
            while (size < 0 || offset < size) {
                val read = window(file, offset, WINDOW_BYTES)
                if (read !is MediaRead.Window) return End.Failed(failureOf(read))
                if (read.size == 0L) return End.Failed(MediaFailure.Broken)
                if (size >= 0 && read.size != size || read.bytes.isEmpty()) return End.Changed
                size = read.size
                out.write(offset, read.bytes, 0, read.bytes.size)
                if (offset == 0L) onStart(read.bytes)
                offset += read.bytes.size
                onRead(offset, size)
            }
            // The name tells the next start that it is whole, also after the phone lost its power.
            out.flush()
        }
        return End.Whole
    }

    /**
     * Once it is asked for, the answer comes over the socket whether or not somebody still waits: nothing
     * tells the computer to stop. So its place stays taken until then, and what came is used.
     */
    private suspend fun window(file: ComputerFile, offset: Long, length: Int): MediaRead {
        currentCoroutineContext().ensureActive()
        return slots.getOrPut(file.hostId) { Semaphore(2) }.withPermit {
            withContext(NonCancellable) { api(file.hostId)?.window(file.path, offset, length) ?: MediaRead.Unreachable }
        }
    }

    /** The files not drawn for the longest go first. */
    private fun trim(newest: Path) {
        val files = folder.children().filter { it.isFile() && it != newest }.sortedByDescending { disk.metadataOrNull(it)?.lastModifiedAtMillis ?: 0 }
        var total = newest.length()
        for (file in files) {
            total += file.length()
            if (total > keptBytes && !file.name.endsWith(PART)) file.remove()
        }
    }

    private fun ByteArray.takeLastBytes(count: Int): ByteArray = copyOfRange((size - count).coerceAtLeast(0), size)

    private fun Path.tail(length: Int): ByteArray = disk.openReadOnly(this).use { open ->
        open.source(open.size() - length).buffer().use { it.readByteArray(length.toLong()) }
    }

    /** No path of the computer stands in the phone's files. The ending stays: a player goes by it. */
    private fun nameOf(file: ComputerFile): String = "${mark(file.hostId)}-${hash(file.address)}.${plain(file.name.substringAfterLast('.', "bin"))}"

    /** Which computer a file is of. */
    private fun mark(hostId: String): String = hash(hostId).take(16)

    private fun hash(key: String): String = sha256Hex(key.encodeToByteArray())

    private fun plain(ending: String): String = ending.filter(Char::isLetterOrDigit).take(5)

    private fun failureOf(read: MediaRead): MediaFailure = when (read) {
        MediaRead.NotFound -> MediaFailure.NotFound
        is MediaRead.TooLarge -> MediaFailure.TooLarge(read.size, read.limit)
        MediaRead.TooOld -> MediaFailure.HostTooOld
        MediaRead.Unreachable -> MediaFailure.NoAnswer
        MediaRead.Locked -> MediaFailure.Locked
        is MediaRead.Refused, is MediaRead.Window -> MediaFailure.Unreadable
    }
}

/** One value for a key, whoever asks for it first. */
private inline fun <K, V> MutableStateFlow<Map<K, V>>.getOrPut(key: K, make: () -> V): V {
    val made = value[key] ?: make()
    return updateAndGet { if (key in it) it else it + (key to made) }.getValue(key)
}

/** For how long something took. */
private fun monotonicNanos(): () -> Long {
    val start = TimeSource.Monotonic.markNow()
    return { start.elapsedNow().inWholeNanoseconds }
}
