package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.NoVideos
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaKind
import java.io.File
import kotlinx.coroutines.test.runTest
import okio.Buffer
import okio.Path.Companion.toOkioPath
import okio.Source
import okio.Timeout
import okio.buffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MediaExportTest {
    @get:Rule
    val disk = TemporaryFolder()

    private val folder by lazy { File(disk.root, "share") }

    private fun item(url: String, kind: ReplyMediaKind = ReplyMediaKind.Image) = ReplyMediaItem(kind, url, alt = "")

    private fun extensionOf(mime: String) = mapOf("image/png" to "png", "image/jpeg" to "jpg", "video/mp4" to "mp4")[mime]

    private suspend fun export(item: ReplyMediaItem) = mediaOf().export(item, folder.toOkioPath(), ::extensionOf)

    @Test
    fun aPictureIsWrittenAndTheOneBeforeGoes() = runTest {
        folder.mkdirs()
        File(folder, "before.png").writeText("old")
        val file = requireNotNull(export(item("data:image/png;base64,AQID")))
        assertEquals("image/png", file.mime)
        assertTrue(file.path.name, file.path.name.matches(Regex("""troupe-\d+\.png""")))
        assertArrayEquals(byteArrayOf(1, 2, 3), file.path.toFile().readBytes())
        assertEquals(listOf(file.path.name), folder.list()?.toList())
    }

    @Test
    fun whatIsTooLongLeavesNothing() = runTest {
        val endless = object : Source {
            override fun read(sink: Buffer, byteCount: Long): Long = byteCount.also { sink.write(ByteArray(it.toInt())) }
            override fun timeout() = Timeout.NONE
            override fun close() = Unit
        }
        val web = object : WebMedia {
            override suspend fun <T : Any> read(url: String, most: Long, use: suspend (MediaSource) -> T?): T? = use(MediaSource("video/mp4", -1, endless.buffer()))
        }
        val loader = ReplyMediaLoader(ComputerFiles(folder.toOkioPath()) { null }, web = web, videoReader = NoVideos)
        val share = File(disk.root, "long")
        assertNull(loader.export(item("https://example.com/long.mp4", ReplyMediaKind.Video), share.toOkioPath(), ::extensionOf))
        assertEquals(emptyList<String>(), share.list()?.toList())
    }

    @Test
    fun aNameIsMadeSafeAndFollowsTheType() {
        fun name(url: String, mime: String) = exportFileName(item(url), mime, ::extensionOf)
        assertEquals("sales_q3.jpg", name("https://example.com/a/sales q3.png?size=2#top", "image/jpeg"))
        assertEquals("chart.svg", name("https://example.com/chart.svg", "image/svg+xml"))
        assertTrue(name("https://example.com/...", "image/png").startsWith("troupe-"))
    }

    @Test
    fun theServedTypeCountsOnlyWhenItFitsTheKind() {
        assertEquals("image/webp", exportMime(item("https://example.com/a.png"), "IMAGE/WEBP"))
        assertEquals("image/png", exportMime(item("https://example.com/a.png"), "text/html"))
        assertEquals("video/mp4", exportMime(item("https://example.com/film", ReplyMediaKind.Video), null))
    }
}
