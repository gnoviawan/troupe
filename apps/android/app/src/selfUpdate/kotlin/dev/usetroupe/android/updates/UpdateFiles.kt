package dev.usetroupe.android.updates

import dev.usetroupe.android.updates.Update.Why
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The downloads, in [dir], which nothing else uses. At most one that is done and one that is not. */
internal class UpdateFiles(private val dir: File, private val io: CoroutineDispatcher = Dispatchers.IO) {
    /** The checked download of [release], or null. */
    suspend fun ready(release: Release): File? = withContext(io) { file(release).takeIf { it.length() == release.size } }

    /** Downloads [release]. Null when it is here, is the file that [release] is about, and [accepts] it. */
    suspend fun take(release: Release, feed: UpdateFeed, accepts: suspend (File) -> Boolean): Why? = withContext(io) {
        dir.mkdirs()
        // This file, Android's own copy of it, and the app that comes out of it.
        if (dir.usableSpace < release.size * 3) return@withContext Why.Room
        val part = File(dir, "part.apk")
        try {
            feed.download(part, release.size)
            when {
                part.length() != release.size || part.inputStream().use { it.sha256() } != release.sha256 -> Why.HalfPublished
                !accepts(part) -> Why.WrongFile
                part.renameTo(file(release)) -> null
                else -> Why.Room
            }
        } catch (_: UpdateFeed.NotThere) {
            Why.HalfPublished
        } catch (_: IOException) {
            Why.Unreachable
        } finally {
            part.delete()
        }
    }

    suspend fun keepOnly(release: Release?) {
        withContext(io) { dir.listFiles()?.forEach { if (release == null || it != file(release)) it.delete() } }
    }

    private fun file(release: Release) = File(dir, "${release.versionCode}-${release.sha256}.apk")
}

/** The SHA-256 of what is left of this stream, as `sha256sum` writes it. [also] gets every piece. */
internal fun InputStream.sha256(also: (bytes: ByteArray, count: Int) -> Unit = { _, _ -> }): String {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(64 * 1024)
    while (true) {
        val read = read(buffer)
        if (read < 0) break
        digest.update(buffer, 0, read)
        also(buffer, read)
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
}
