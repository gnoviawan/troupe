package dev.usetroupe.android.ui

import android.util.LruCache
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.job
import kotlinx.coroutines.launch

private const val KEPT_SHAPES = 1_000

private const val DATA = "data:"

/**
 * Width over height of every picture seen, so a chat that is opened again holds the right place for
 * each before a byte of it is read. [file] outlives the app's process and names no address, only its
 * hash; null keeps them in memory.
 */
class PictureShapes(private val file: File? = null) {
    private val disk = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))
    private val shapes = LruCache<String, Float>(KEPT_SHAPES)

    init {
        if (file != null) disk.launch { read(file) }
    }

    operator fun get(url: String): Float? = shapes.get(keyOf(url))

    operator fun set(url: String, ratio: Float) {
        val key = keyOf(url)
        val before = shapes.put(key, ratio)
        if (file == null || key.startsWith(DATA) || before != null && abs(before - ratio) < 0.001f) return
        disk.launch { quietly { file.appendText("$key $ratio\n") } }
    }

    /** Once everything known so far is read and written. */
    internal suspend fun settled() = disk.coroutineContext.job.children.toList().forEach { job: Job -> job.join() }

    private fun read(file: File) = quietly {
        if (!file.isFile) return@quietly
        val lines = file.readLines()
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
        else MessageDigest.getInstance("SHA-256").digest(url.toByteArray()).take(12).joinToString("") { "%02x".format(it) }
}
