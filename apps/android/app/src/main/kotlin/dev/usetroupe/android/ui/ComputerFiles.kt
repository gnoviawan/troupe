package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.MediaApi
import dev.usetroupe.android.core.data.workspace.MediaRead
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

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

/** How often a file that changes while it is read is started again. */
private const val READS = 3

/**
 * Pictures and videos of the computers, read through [api] and kept as files in [folder] while the
 * app runs. The host sends no date with a file, so a kept one is compared by its length and its last
 * bytes each time it is asked for. [api] is null for a computer that is not on screen.
 */
class ComputerFiles(
    private val folder: File,
    private val keptBytes: Long = KEPT_BYTES,
    private val nanos: () -> Long = System::nanoTime,
    private val api: (hostId: String) -> MediaApi?,
) {
    sealed interface Answer {
        /** [version] is another one each time the file's bytes changed. */
        data class Got(val file: File, val version: Long) : Answer

        data class Missing(val why: MediaFailure) : Answer
    }

    sealed interface Look {
        data class There(val size: Long) : Look

        data class Missing(val why: MediaFailure) : Look
    }

    private class Kept(val version: Long, val checkedAt: Long)

    private val locks = ConcurrentHashMap<String, Mutex>()
    private val kept = ConcurrentHashMap<String, Kept>()

    /** Two at a time for each computer: the chat's own messages use the same connection. */
    private val slots = ConcurrentHashMap<String, Semaphore>()

    private var emptied = false

    /** The computers this phone knows, as [mark]s; null until they are read. */
    @Volatile
    private var saved: Set<String>? = null

    /**
     * Forgets the files of every other computer. The first call, at the start of the app, also takes
     * what an earlier run left.
     */
    suspend fun keepOnly(hostIds: Collection<String>) = withContext(Dispatchers.IO) {
        val marks = hostIds.mapTo(HashSet(), ::mark)
        saved = marks
        prepare()
        // A read on its way loses its part here too, and ends without a file.
        folder.listFiles().orEmpty().filterNot { it.name.substringBefore('-') in marks }.forEach(::drop)
    }

    /** What an earlier run left goes: how old it is, nothing tells. */
    @Synchronized
    private fun prepare() {
        if (!emptied) folder.deleteRecursively()
        emptied = true
        folder.mkdirs()
    }

    /** The bytes of [file] as the computer has them now. [onStart] gets the first of them when they had to be read, [onRead] how far it is. */
    suspend fun get(
        file: ComputerFile,
        onStart: (head: ByteArray) -> Unit = {},
        onRead: (read: Long, size: Long) -> Unit = { _, _ -> },
    ): Answer = withContext(Dispatchers.IO) {
        if (saved?.contains(mark(file.hostId)) == false) return@withContext Answer.Missing(MediaFailure.NoAnswer)
        prepare()
        val name = nameOf(file)
        locks.computeIfAbsent(name) { Mutex() }.withLock {
            try {
                val target = File(folder, name)
                (if (target.isFile) keptOr(file, target) else null) ?: read(file, target, onStart, onRead)
            } catch (_: IOException) {
                Answer.Missing(MediaFailure.Unreadable)
            }
        }
    }

    /** The kept bytes of [file], without a look at the computer. */
    fun kept(file: ComputerFile): File? = File(folder, nameOf(file)).takeIf { kept.containsKey(it.name) && it.isFile }

    /** A file of the app's own next to the kept ones, for a player that takes no `data:` url. */
    suspend fun own(key: String, ending: String, bytes: () -> ByteArray?): File? = withContext(Dispatchers.IO) {
        prepare()
        val file = File(folder, "own-${hash(key)}.${plain(ending)}")
        try {
            if (!file.isFile) file.writeBytes(bytes() ?: return@withContext null)
            file
        } catch (_: IOException) {
            null
        }
    }

    /** Whether [file] is there and how big it is, for one byte of it. */
    suspend fun look(file: ComputerFile): Look = when (val read = window(file, 0, 1)) {
        is MediaRead.Window -> if (read.size > 0) Look.There(read.size) else Look.Missing(MediaFailure.Broken)
        else -> Look.Missing(failureOf(read))
    }

    /** The answer for the kept [target], or null when it has to be read again. */
    private suspend fun keptOr(file: ComputerFile, target: File): Answer? {
        val known = kept[target.name] ?: return null
        val got = Answer.Got(target, known.version)
        if (nanos() - known.checkedAt < CHECKED_FOR_NANOS) return got
        val length = target.length()
        val tail = minOf(length, TAIL_BYTES.toLong()).toInt()
        return when (val now = window(file, length - tail, tail)) {
            // A computer that knows no windows sends the whole file, which ends alike.
            is MediaRead.Window -> if (now.size == length && now.bytes.takeLastBytes(tail).contentEquals(target.tail(tail))) {
                kept[target.name] = Kept(known.version, nanos())
                target.setLastModified(System.currentTimeMillis())
                got
            } else {
                null
            }
            // What it was is better than nothing while the computer is away.
            MediaRead.Unreachable -> got
            // It is being written again.
            MediaRead.Locked -> Answer.Missing(failureOf(now))
            else -> {
                drop(target)
                Answer.Missing(failureOf(now))
            }
        }
    }

    private suspend fun read(file: ComputerFile, target: File, onStart: (ByteArray) -> Unit, onRead: (Long, Long) -> Unit): Answer {
        val part = File(folder, "${target.name}.part")
        try {
            repeat(READS) {
                when (val end = readOnce(file, part, onStart, onRead)) {
                    End.Changed -> Unit
                    End.Whole -> {
                        if (!part.renameTo(target)) throw IOException("cannot keep a read file")
                        val version = (kept[target.name]?.version ?: 0) + 1
                        kept[target.name] = Kept(version, nanos())
                        trim(target)
                        return Answer.Got(target, version)
                    }
                    is End.Failed -> return Answer.Missing(end.why)
                }
            }
            return Answer.Missing(MediaFailure.Broken)
        } finally {
            part.delete()
        }
    }

    private sealed interface End {
        data object Whole : End

        /** Its length changed on the way: the parts are of two files. */
        data object Changed : End

        data class Failed(val why: MediaFailure) : End
    }

    private suspend fun readOnce(file: ComputerFile, part: File, onStart: (ByteArray) -> Unit, onRead: (Long, Long) -> Unit): End {
        var offset = 0L
        var size = -1L
        part.outputStream().use { out ->
            while (size < 0 || offset < size) {
                val read = window(file, offset, WINDOW_BYTES)
                if (read !is MediaRead.Window) return End.Failed(failureOf(read))
                if (read.size == 0L) return End.Failed(MediaFailure.Broken)
                if (size >= 0 && read.size != size || read.bytes.isEmpty()) return End.Changed
                size = read.size
                out.write(read.bytes)
                if (offset == 0L) onStart(read.bytes)
                offset += read.bytes.size
                onRead(offset, size)
            }
        }
        return End.Whole
    }

    /**
     * Once it is asked for, the answer comes over the socket whether or not somebody still waits: nothing
     * tells the computer to stop. So its place stays taken until then, and what came is used.
     */
    private suspend fun window(file: ComputerFile, offset: Long, length: Int): MediaRead {
        currentCoroutineContext().ensureActive()
        return slots.computeIfAbsent(file.hostId) { Semaphore(2) }.withPermit {
            withContext(NonCancellable) { api(file.hostId)?.window(file.path, offset, length) ?: MediaRead.Unreachable }
        }
    }

    /** The files not drawn for the longest go first. */
    private fun trim(newest: File) {
        val files = folder.listFiles().orEmpty().filter { it.isFile && it != newest }.sortedByDescending { it.lastModified() }
        var total = newest.length()
        for (file in files) {
            total += file.length()
            if (total > keptBytes && !file.name.endsWith(".part")) drop(file)
        }
    }

    private fun drop(file: File) {
        file.delete()
    }

    private fun ByteArray.takeLastBytes(count: Int): ByteArray = copyOfRange((size - count).coerceAtLeast(0), size)

    private fun File.tail(length: Int): ByteArray = RandomAccessFile(this, "r").use { open ->
        open.seek(open.length() - length)
        ByteArray(length).also(open::readFully)
    }

    /** No path of the computer stands in the phone's files. The ending stays: a player goes by it. */
    private fun nameOf(file: ComputerFile): String = "${mark(file.hostId)}-${hash(file.address)}.${plain(file.name.substringAfterLast('.', "bin"))}"

    /** Which computer a file is of. */
    private fun mark(hostId: String): String = hash(hostId).take(16)

    private fun hash(key: String): String =
        MessageDigest.getInstance("SHA-256").digest(key.toByteArray()).joinToString("") { "%02x".format(it) }

    private fun plain(ending: String): String = ending.filter(Char::isLetterOrDigit).take(5)

    private fun failureOf(read: MediaRead): MediaFailure = when (read) {
        MediaRead.NotFound -> MediaFailure.NotFound
        is MediaRead.TooLarge -> MediaFailure.TooLarge(read.size, read.limit)
        MediaRead.TooOld -> MediaFailure.HostTooOld
        MediaRead.Unreachable -> MediaFailure.NoAnswer
        MediaRead.Locked -> MediaFailure.Broken
        is MediaRead.Refused, is MediaRead.Window -> MediaFailure.Unreadable
    }
}
