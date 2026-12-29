package dev.usetroupe.android.ui

import android.graphics.Bitmap
import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.PlayState
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.flow.transformWhile
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34])
class ReplyMediaLoaderTest {
    @get:Rule
    val disk = TemporaryFolder()

    private val host = FakeMediaHost()
    private var now = 0L
    private val loader by lazy {
        ReplyMediaLoader(ComputerFiles(File(disk.root, "media"), nanos = { now.also { now += 3_000_000_000L } }) { host.api })
    }
    private val sales = ComputerFile("host-a", "/work/alpha/sales.png")

    private fun png(width: Int, height: Int): ByteArray = ByteArrayOutputStream().also {
        Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
    }.toByteArray()

    /** Every state until the first picture. */
    private suspend fun untilShown(works: Boolean, each: (MediaImageState) -> Unit = {}) =
        loader.follow(sales.address, 1024, works).onEach { each(it) }.transformWhile { emit(it); it !is MediaImageState.Ready }.toList()

    private fun size(state: MediaImageState) = (state as MediaImageState.Ready).bitmap.let { it.width to it.height }

    @Test
    fun `a picture of the computer holds its place and then shows`() = runTest {
        host.files[sales.path] = png(400, 200)
        val states = untilShown(works = false)
        assertEquals(MediaImageState.Loading(2f), states.first())
        assertEquals(400 to 200, size(states.last()))
        assertEquals(400, loader.shown(sales.address, 1024)?.width)
        assertEquals(2f, loader.ratio(sales.address))
    }

    @Test
    fun `a picture written a moment later shows without a new look by the reader`() = runTest {
        val states = untilShown(works = true) { if (it is MediaImageState.Failed) host.files[sales.path] = png(30, 40) }
        assertEquals(MediaImageState.Failed(MediaFailure.NotFound), states.first())
        assertEquals(30 to 40, size(states.last()))
    }

    @Test
    fun `an older computer is asked once and again on its next connection`() = runTest {
        listOf("not_implemented", "HTTP_INVOKE_TOO_LARGE").forEach { code ->
            host.files[sales.path] = png(30, 40)
            host.refusal = code
            val before = host.refused.get()
            val asked = mutableListOf<Int>()
            val old = ReplyMediaLoader(ComputerFiles(File(disk.root, code)) { host.api }, reconnected = { id ->
                assertEquals("host-a", id)
                asked += host.refused.get() - before
                host.refusal = null
            })
            val states = old.follow(sales.address, 1024, works = true).transformWhile { emit(it); it !is MediaImageState.Ready }.toList()
            assertEquals(code, MediaImageState.Failed(MediaFailure.HostTooOld), states.first())
            assertEquals(30 to 40, size(states.last()))
            assertEquals("asked before the new connection", listOf(1), asked)
        }
    }

    @Test
    fun `without news of a connection an older computer is left alone`() = runTest {
        host.refusal = "not_implemented"
        assertEquals(listOf(MediaImageState.Failed(MediaFailure.HostTooOld)), loader.follow(sales.address, 1024, works = true).toList())
        assertEquals(1, host.refused.get())
    }

    @Test
    fun `a half written picture is read again when it is whole`() = runTest {
        val whole = png(300, 100)
        host.files[sales.path] = whole.copyOf(20)
        val states = untilShown(works = true) { if (it is MediaImageState.Failed) host.files[sales.path] = whole }
        assertTrue(MediaImageState.Failed(MediaFailure.Broken) in states)
        assertEquals(300 to 100, size(states.last()))
    }

    @Test
    fun `a picture that Windows keeps locked while it is written shows once it is free`() = runTest {
        host.files[sales.path] = png(300, 100)
        host.locked = sales.path
        val states = untilShown(works = false) { if (it is MediaImageState.Failed) host.locked = null }
        assertEquals("$states", 300 to 100, (states.last() as? MediaImageState.Ready)?.let(::size))
    }

    @Test
    fun `a picture written over is not shown as it was`() = runTest {
        host.files[sales.path] = png(40, 40)
        untilShown(works = false)
        host.files[sales.path] = png(80, 40)
        val states = loader.follow(sales.address, 1024, works = false).toList()
        assertEquals(listOf(40 to 40, 80 to 40), states.map(::size))
    }

    @Test
    fun `a picture that was shown stays when its file is gone`() = runTest {
        host.files[sales.path] = png(40, 40)
        untilShown(works = false)
        host.files.clear()
        assertEquals(listOf(40 to 40), loader.follow(sales.address, 1024, works = false).toList().map(::size))
    }

    @Test
    fun `a lost connection is waited for`() = runTest {
        host.files[sales.path] = png(40, 40)
        host.away = true
        val states = untilShown(works = false) { if (it is MediaImageState.Failed) host.away = false }
        assertEquals(MediaImageState.Failed(MediaFailure.NoAnswer), states.first())
        assertEquals(40 to 40, size(states.last()))
    }

    @Test
    fun `a picture of a computer that was removed is forgotten`() = runTest {
        host.files[sales.path] = png(40, 40)
        untilShown(works = false)
        loader.keepOnly(listOf("host-a", "host-b"))
        assertEquals(40, loader.shown(sales.address, 1024)?.width)
        loader.keepOnly(listOf("host-b"))
        assertNull(loader.shown(sales.address, 1024))
        assertNull(loader.image(sales.address, 1024))
    }

    @Test
    fun `a drawing shows at its own shape and opens nothing by itself`() = runTest {
        val svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect width="200" height="100" fill="#c33"/><text x="9" y="50">Sales</text></svg>"""
        host.files[sales.path] = svg.toByteArray()
        val drawn = loader.image(sales.address, 512)
        assertEquals(512 to 256, drawn?.let { it.width to it.height })
        host.files[sales.path] = """<!DOCTYPE svg [<!ENTITY a "aaaa">]>$svg""".toByteArray()
        assertNull(loader.image(sales.address, 512))
    }

    @Test
    fun `a video is not fetched before it is played`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(700_000)
        assertEquals(700_000L, loader.videoInfo(run.address)?.sizeBytes)
        assertEquals(1, host.asked.size)

        val steps = loader.play(run.address).toList()
        assertEquals(PlayState.Loading(700_000, 700_000), steps[steps.size - 2])
        assertEquals(700_000L, File((steps.last() as PlayState.Ready).source).length())

        val none = ComputerFile("host-a", "/work/alpha/none.mp4")
        assertEquals(MediaFailure.NotFound, loader.videoInfo(none.address)?.failure)
        assertEquals(PlayState.Failed(MediaFailure.NotFound), loader.play(none.address).toList().last())
    }

    @Test
    fun `save and share get the bytes of the computer`() = runTest {
        val picture = png(40, 40)
        host.files[sales.path] = picture
        loader.open(sales.address)!!.use {
            assertEquals("image/png", it.mime)
            assertArrayEquals(picture, it.stream.readBytes())
        }
        assertNull(loader.open(ComputerFile("host-a", "/work/none.png").address))
    }
}
