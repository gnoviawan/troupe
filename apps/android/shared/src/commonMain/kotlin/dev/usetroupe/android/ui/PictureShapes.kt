package dev.usetroupe.android.ui

import androidx.collection.LruCache
import dev.usetroupe.android.core.model.platform.sha256Hex
import dev.usetroupe.android.platform.disk
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.platform.isFile
import dev.usetroupe.android.platform.writeText
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import okio.IOException
import okio.Path
import okio.buffer
import okio.use

private const val KEPT_SHAPES = 1_000

private const val DATA = "data:"

/**
 * Width over height of every picture seen, so a chat that is opened again holds the right place for
 * each before a byte of it is read. [file] outlives the app's process and names no address, only its
 * hash; null keeps them in memory.
 */
class PictureShapes(private val file: Path? = null) {
    private val writer = CoroutineScope(SupervisorJob() + ioDispatcher.limitedParallelism(1))
    private val shapes = LruCache<String, Float>(KEPT_SHAPES)

    init {
        if (file != null) writer.launch { read(file) }
    }

    operator fun get(url: String): Float? = shapes.get(keyOf(url))

    operator fun set(url: String, ratio: Float) {
        val key = keyOf(url)
        val before = shapes.put(key, ratio)
        if (file == null || key.startsWith(DATA) || before != null && abs(before - ratio) < 0.001f) return
        writer.launch { quietly { disk.appendingSink(file).buffer().use { it.writeUtf8("$key $ratio\n") } } }
    }

    /** Once everything known so far is read and written. */
    internal suspend fun settled() = writer.coroutineContext.job.children.toList().forEach { job: Job -> job.join() }

    private fun read(file: Path) = quietly {
        if (!file.isFile()) return@quietly
        val lines = disk.read(file) { generateSequence { readUtf8Line() }.toList() }
        val last = LinkedHashMap<String, Float>()
        for (line in lines) {
            val ratio = line.substringAfter(' ', "").toFloatOrNull()?.takeIf { it.isFinite() && it > 0f } ?: continue
            val key = line.substringBefore(' ')
            last.remove(key)
            last[key] = ratio
        }
        val kept = last.entries.toList().takeLast(KEPT_SHAPES)
        for ((key, ratio) in kept) if (shapes.get(key) == null) shapes.put(key, ratio)
        if (lines.size > 2 * KEPT_SHAPES) file.writeText(kept.joinToString("") { (key, ratio) -> "$key $ratio\n" })
    }

    private inline fun quietly(work: () -> Unit) {
        try {
            work()
        } catch (_: IOException) {
            // Only the place of a picture is lost, and the picture itself tells it again.
        }
    }

    /** What is kept in memory. */
    internal fun keys(): Set<String> = shapes.snapshot().keys

    /**
     * Never the address itself. A `data:` url is the picture, megabytes long: its key costs one pass over
     * it, which the string remembers, and it is not written down, since the picture is there without a wait.
     */
    private fun keyOf(url: String): String =
        if (url.startsWith(DATA, ignoreCase = true)) "$DATA${url.length}:${url.hashCode()}"
        else sha256Hex(url.encodeToByteArray()).take(24)
}
