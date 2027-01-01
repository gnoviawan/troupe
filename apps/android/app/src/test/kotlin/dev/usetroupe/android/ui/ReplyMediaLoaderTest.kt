package dev.usetroupe.android.ui

import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.NoVideos
import dev.usetroupe.android.fakes.NoWeb
import dev.usetroupe.android.fakes.mediaOf
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.feature.chat.transcript.media.MediaImageState
import dev.usetroupe.android.feature.chat.transcript.media.MediaParts
import dev.usetroupe.android.feature.chat.transcript.media.PlayState
import dev.usetroupe.android.feature.chat.transcript.media.mediaFailureText
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.session.LinkState
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.flow.transformWhile
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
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
import org.robolectric.shadows.ShadowMediaMetadataRetriever
import org.robolectric.shadows.util.DataSource

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34])
class ReplyMediaLoaderTest {
    @get:Rule
    val disk = TemporaryFolder()

    private val host = FakeMediaHost()
    private var now = 0L
    private val loader by lazy {
        ReplyMediaLoader(ComputerFiles(File(disk.root, "media").toOkioPath(), nanos = { now.also { now += 3_000_000_000L } }) { host.api }, web = NoWeb, videoReader = RetrieverVideoReader)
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
            val old = ReplyMediaLoader(ComputerFiles(File(disk.root, code).toOkioPath()) { host.api }, web = NoWeb, videoReader = NoVideos, reconnected = { id ->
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

    /** A computer whose link is [link], over the folder every loader of the app shares. */
    private fun sessions(link: LinkState) = FakeSessions(FakeWorkspace().apply { media = host.api }, link)

    /** No earlier run of the tests has it. */
    private fun fresh() = ComputerFile(Fixtures.HOST_A, "/work/alpha/${System.nanoTime()}.png")

    private fun words(state: MediaImageState) = mediaFailureText("Sales", (state as MediaImageState.Failed).why)

    @Test
    fun `while the computer is away the copy on the phone shows and nothing is asked`() = runTest {
        val chart = fresh()
        host.files[chart.path] = png(40, 20)
        mediaOf(sessions(LinkState.Connected(write = true))).follow(chart.address, 1024, works = false).toList()
        val before = host.asked.size

        val away = sessions(LinkState.Reconnecting(1))
        val asked = mutableListOf<Int>()
        val states = mediaOf(away).follow(chart.address, 1024, works = false).onEach {
            asked += host.asked.size
            host.files[chart.path] = png(80, 20)
            away.setLink(LinkState.Connected(write = true))
        }.toList()

        assertEquals("compared when the computer is back", listOf(40 to 20, 80 to 20), states.map(::size))
        assertEquals(before, asked.first())
    }

    @Test
    fun `without a copy the reason is said after the grace and the picture comes with the connection`() = runTest {
        val chart = fresh()
        host.files[chart.path] = png(40, 20)
        val away = sessions(LinkState.Reconnecting(1))
        var saidAt = 0L
        val states = mediaOf(away).follow(chart.address, 1024, works = false).onEach {
            if (it !is MediaImageState.Failed) return@onEach
            saidAt = testScheduler.currentTime
            assertEquals("nothing is asked", 0, host.asked.size)
            away.setLink(LinkState.Connected(write = true))
        }.toList()

        assertEquals("Sales shows here once this computer is connected", words(states.first()))
        assertTrue("said at $saidAt", saidAt >= ReconnectEscalation.SAID_AFTER_MS)
        assertEquals(1, states.count { it is MediaImageState.Failed })
        assertEquals(40 to 20, size(states.last()))
    }

    private fun linked(link: Flow<Reach>) =
        ReplyMediaLoader(ComputerFiles(File(disk.root, "media").toOkioPath(), nanos = { now.also { now += 3_000_000_000L } }) { host.api }, reach = { link }, web = NoWeb, videoReader = RetrieverVideoReader)

    @Test
    fun `a connection that is made again at once is not called away`() = runTest {
        host.files[sales.path] = png(40, 20)
        val link = MutableStateFlow(Reach.Quiet)
        launch {
            delay(900)
            link.value = Reach.Here
        }
        val states = linked(link).follow(sales.address, 1024, works = false).toList()
        assertTrue("$states", states.none { it is MediaImageState.Failed })
        assertEquals(40 to 20, size(states.last()))
    }

    @Test
    fun `a connection that goes in the middle of a read is said, and the answer is used`() = runTest {
        host.files[sales.path] = png(40, 20)
        val answers = CompletableDeferred<Unit>().also { host.answers = it }
        val link = MutableStateFlow(Reach.Here)
        launch(Dispatchers.IO) {
            while (host.asked.isEmpty()) delay(5)
            link.value = Reach.Away
        }
        val states = linked(link).follow(sales.address, 1024, works = false).onEach {
            if (it !is MediaImageState.Failed) return@onEach
            link.value = Reach.Here
            answers.complete(Unit)
        }.toList()
        assertEquals(MediaImageState.Failed(MediaFailure.Away), states.first())
        assertEquals(40 to 20, size(states.last()))
    }

    @Test
    fun `a video of a computer that is away says so and plays when it is back`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(1_000)
        val link = MutableStateFlow(Reach.Away)
        val away = linked(link)
        assertEquals(MediaFailure.Away, away.videoInfo(run.address)?.failure)
        assertEquals(0, host.asked.size)

        val steps = away.play(run.address).onEach { if (it is PlayState.Failed) link.value = Reach.Here }.toList()
        assertTrue(PlayState.Failed(MediaFailure.Away) in steps)
        assertEquals(1_000L, File((steps.last() as PlayState.Ready).source).length())

        link.value = Reach.Away
        val asked = host.asked.size
        assertTrue(away.play(run.address).toList().last() is PlayState.Ready)
        assertEquals("the copy plays", asked, host.asked.size)
    }

    @Test
    fun `a file that stays locked is left alone after three tries`() = runTest {
        host.files[sales.path] = png(40, 20)
        host.locked = sales.path
        val states = loader.follow(sales.address, 1024, works = true).toList()
        assertEquals(3, host.asked.size)
        assertEquals("Sales couldn't be read", words(states.last()))
        host.locked = null
        assertEquals("looked at anew", 40 to 20, size(loader.follow(sales.address, 1024, works = false).toList().last()))
    }

    @Test
    fun `a picture that was read in between is not left alone at the next lock`() = runTest {
        host.files[sales.path] = png(40, 20)
        host.lockedNext += listOf(true, true, false, true, true)
        val states = loader.follow(sales.address, 1024, works = true).toList()
        assertEquals("the second look goes on until it is free", 6, host.asked.size)
        assertEquals(40 to 20, size(states.last()))
    }

    @Test
    fun `the copy on the phone is used when the connection goes at the moment it is needed`() = runTest {
        val picture = png(40, 20).also { host.files[sales.path] = it }
        untilShown(works = false)
        val asked = host.asked.size
        var looks = 0
        val link = flow { emit(if (looks++ == 0) Reach.Here else Reach.Away) }
        assertArrayEquals(picture, linked(link).read(sales.address) { it.source.readByteArray() })
        assertEquals(asked, host.asked.size)
    }

    @Test
    fun `after a new start the copy shows before the computer is asked`() = runTest {
        host.files[sales.path] = png(40, 20)
        untilShown(works = false)
        val shown = CompletableDeferred<Unit>()
        val link = flow {
            shown.await()
            emit(Reach.Here)
        }
        val states = linked(link).follow(sales.address, 1024, works = false).onEach { shown.complete(Unit) }.toList()
        assertEquals("the same picture is drawn once", listOf(40 to 20), states.map(::size))
    }

    @Test
    fun `a copy that could not be compared is compared once there is an answer`() = runTest {
        host.files[sales.path] = png(40, 20)
        untilShown(works = false)
        host.files[sales.path] = png(80, 20)
        host.away = true
        var looks = 0
        // The third look at the connection comes before the second question.
        val link = flow {
            if (++looks > 2) host.away = false
            emit(Reach.Here)
        }
        assertEquals(listOf(40 to 20, 80 to 20), linked(link).follow(sales.address, 1024, works = false).toList().map(::size))
    }

    @Test
    fun `the copy on the phone shows while the file is written again`() = runTest {
        host.files[sales.path] = png(40, 20)
        untilShown(works = false)
        host.locked = sales.path
        val next = linked(MutableStateFlow(Reach.Here))
        assertEquals(40, next.image(sales.address, 512)?.width)
        val states = next.follow(sales.address, 1024, works = false).onEach {
            host.files[sales.path] = png(80, 20)
            host.locked = null
        }.toList()
        assertEquals(listOf(40 to 20, 80 to 20), states.map(::size))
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
    fun `a phone that plays in parts begins with the first of them`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(700_000)
        val files = ComputerFiles(File(disk.root, "media").toOkioPath()) { host.api }
        val loader = ReplyMediaLoader(files, web = NoWeb, videoReader = NoVideos, inParts = true)

        val parts = (loader.play(run.address).toList().last() as PlayState.InParts).parts
        assertEquals(1, host.asked.size)
        for (at in 0L until 700_000L step 131_072) parts.read(at, 1)
        parts.close()
        assertTrue("the copy plays", loader.play(run.address).toList().last() is PlayState.Ready)

        val none = ComputerFile("host-a", "/work/alpha/none.mp4")
        assertEquals(PlayState.Failed(MediaFailure.NotFound), loader.play(none.address).toList().last())
    }

    /** A player of its own would follow a redirect to anywhere. */
    @Test
    fun `a phone that plays in parts never hands over an address`() = runTest {
        val film = object : MediaParts {
            override val name = "film.mp4"
            override val size = 10L

            override suspend fun read(offset: Long, most: Int) = ByteArray(0)

            override suspend fun close() = Unit
        }
        val web = object : WebMedia by NoWeb {
            override suspend fun open(url: String, whole: Boolean, onLost: () -> Unit) = film.takeIf { url == "https://example.com/film.mp4" && whole }
        }
        fun playing(inParts: Boolean) = ReplyMediaLoader(ComputerFiles(File(disk.root, "media").toOkioPath()) { host.api }, web = web, videoReader = NoVideos, inParts = inParts)

        assertEquals(film, (playing(inParts = true).play(" https://example.com/film.mp4").toList().last() as PlayState.InParts).parts)
        for (url in listOf("https://example.com/gone.mp4", "http://example.com/film.mp4")) {
            assertEquals(PlayState.Failed(MediaFailure.Unreadable), playing(inParts = true).play(url).toList().last())
        }
        assertEquals(PlayState.Ready("https://example.com/film.mp4"), playing(inParts = false).play("https://example.com/film.mp4").toList().last())
    }

    /** Plays [video], so that the phone has its bytes; they say that it takes [ms]. */
    private suspend fun ReplyMediaLoader.played(video: ComputerFile, ms: Long) {
        val copy = (play(video.address).toList().last() as PlayState.Ready).source
        ShadowMediaMetadataRetriever.addMetadata(DataSource.toDataSource(copy), MediaMetadataRetriever.METADATA_KEY_DURATION, ms.toString())
    }

    @Test
    fun `a video that was made again is not shown as it was`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(1_000)
        loader.played(run, ms = 5_000)
        assertEquals(listOf(5_000L), loader.followVideo(run.address, works = false).toList().map { it?.durationMs })

        host.files[run.path] = ByteArray(2_000)
        val now = loader.followVideo(run.address, works = false).toList()
        assertEquals("the copy shows until the computer has answered", listOf(5_000L, null), now.map { it?.durationMs })
        assertEquals(2_000L, now.last()?.sizeBytes)
        assertEquals("and does not come back", listOf(null), loader.followVideo(run.address, works = false).toList().map { it?.durationMs })

        loader.played(run, ms = 7_000)
        assertEquals(listOf(7_000L), loader.followVideo(run.address, works = false).toList().map { it?.durationMs })
    }

    @Test
    fun `a video that cannot be looked at for a moment is looked at again`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(1_000)
        loader.played(run, ms = 5_000)
        host.files[run.path] = ByteArray(2_000)
        host.lockedNext += true
        val infos = loader.followVideo(run.address, works = false).toList()
        assertEquals(listOf(5_000L to null, null to 2_000L), infos.map { it?.durationMs to it?.sizeBytes })
    }

    @Test
    fun `the copy of a video shows while the computer is away and is compared when it is back`() = runTest {
        val run = ComputerFile("host-a", "/work/alpha/run.mp4")
        host.files[run.path] = ByteArray(1_000)
        val link = MutableStateFlow(Reach.Here)
        val phone = linked(link)
        phone.played(run, ms = 5_000)
        link.value = Reach.Away
        host.files[run.path] = ByteArray(2_000)
        val asked = host.asked.size
        val infos = phone.followVideo(run.address, works = false).onEach {
            if (it?.durationMs == null) return@onEach
            assertEquals("nothing is asked of a computer that is away", asked, host.asked.size)
            link.value = Reach.Here
        }.toList()
        assertEquals(listOf(5_000L to null, null to 2_000L), infos.map { it?.durationMs to it?.sizeBytes })

        link.value = Reach.Away
        assertEquals("the phone knows better by now", MediaFailure.Away, phone.followVideo(run.address, works = false).first()?.failure)
    }

    @Test
    fun `save and share get the bytes of the computer`() = runTest {
        val picture = png(40, 40)
        host.files[sales.path] = picture
        val read = loader.read(sales.address) {
            assertEquals("image/png", it.mime)
            it.source.readByteArray()
        }
        assertArrayEquals(picture, read)
        assertNull(loader.read(ComputerFile("host-a", "/work/none.png").address) { it.source.readByteArray() })
    }
}
