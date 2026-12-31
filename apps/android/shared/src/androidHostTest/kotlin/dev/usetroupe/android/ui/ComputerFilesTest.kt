package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
import dev.usetroupe.android.platform.length
import dev.usetroupe.android.platform.setLastModified
import java.io.File
import kotlin.random.Random
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ComputerFilesTest {
    @get:Rule
    val disk = TemporaryFolder()

    private val host = FakeMediaHost()
    private var now = 0L
    private val sales = ComputerFile("host-a", "/work/alpha/sales.png")

    private fun folder() = File(disk.root, "media")

    private fun files(keptBytes: Long = 10_000_000) =
        ComputerFiles(folder().toOkioPath(), keptBytes, nanos = { now }) { id -> host.api.takeIf { id == "host-a" } }

    private fun ComputerFiles.read(file: ComputerFile) = runBlocking { get(file) }

    private fun bytes(answer: ComputerFiles.Answer) = (answer as ComputerFiles.Answer.Got).file.toFile().readBytes()

    private fun later() {
        now += 3_000_000_000L
    }

    @Test
    fun `a file comes in parts and is asked for once`() {
        val files = files()
        val picture = Random(1).nextBytes(1_300_000)
        host.files[sales.path] = picture
        val steps = mutableListOf<Pair<Long, Long>>()

        val got = runBlocking {
            files.get(sales, onRead = { read, size -> steps += read to size })
            List(3) { async { files.get(sales) } }.awaitAll()
        }

        got.forEach { assertArrayEquals(picture, bytes(it)) }
        assertEquals(List(10) { it * 131_072L }, host.asked.map { it.second })
        assertEquals(List(9) { (it + 1) * 131_072L } + 1_300_000L, steps.map { it.first })
        assertTrue(steps.all { it.second == 1_300_000L })
    }

    /** Nothing tells the computer to stop, so a place that is free too early puts one more picture before the chat's words. */
    @Test
    fun `a row that goes keeps its place until the computer has answered`() = runBlocking {
        val files = files()
        val rows = List(3) { sales.copy(path = "/work/alpha/$it.png") }
        rows.forEach { host.files[it.path] = ByteArray(1_000) }
        val answers = CompletableDeferred<Unit>().also { host.answers = it }
        val gone = rows.take(2).map { launch(Dispatchers.IO) { files.get(it) } }
        withTimeout(10_000) { while (host.asked.size < 2) delay(5) }
        gone.forEach { it.cancel() }

        val third = async(Dispatchers.IO) { files.get(rows[2]) }
        delay(300)
        assertEquals(2, host.asked.size)

        answers.complete(Unit)
        assertEquals(1_000, bytes(third.await()).size)
        gone.joinAll()
        assertEquals("what still came for them is kept", 2, rows.take(2).count { files.kept(it) != null })
    }

    @Test
    fun `a large file is not read on for a row that went`() = runBlocking {
        val files = files()
        host.files[sales.path] = ByteArray(1_300_000)
        val answers = CompletableDeferred<Unit>().also { host.answers = it }
        val gone = launch(Dispatchers.IO) { files.get(sales) }
        withTimeout(10_000) { while (host.asked.isEmpty()) delay(5) }
        gone.cancel()
        answers.complete(Unit)
        gone.join()
        assertEquals(1, host.asked.size)
        assertEquals(emptyList<String>(), folder().list().orEmpty().toList())
    }

    @Test
    fun `a computer that does not answer holds up no other one`() = runBlocking {
        val other = FakeMediaHost().also { it.files[sales.path] = ByteArray(1_000) }
        val files = ComputerFiles(folder().toOkioPath(), nanos = { now }) { id -> if (id == "host-a") host.api else other.api }
        val answers = CompletableDeferred<Unit>().also { host.answers = it }
        val waiting = List(2) { launch(Dispatchers.IO) { files.get(sales.copy(path = "/work/$it.png")) } }
        withTimeout(10_000) { while (host.asked.size < 2) delay(5) }
        assertEquals(1_000, withTimeout(10_000) { bytes(files.get(sales.copy(hostId = "host-b"))) }.size)
        answers.complete(Unit)
        waiting.joinAll()
    }

    @Test
    fun `the files of a computer go with it`() = runBlocking {
        val files = ComputerFiles(folder().toOkioPath(), nanos = { now }) { host.api }
        host.files[sales.path] = ByteArray(1_000)
        val there = sales.copy(hostId = "host-b")
        files.keepOnly(listOf("host-a", "host-b"))
        files.get(sales)
        files.get(there)
        assertEquals(2, folder().list().orEmpty().size)

        // Half of one is still on its way.
        val answers = CompletableDeferred<Unit>().also { host.answers = it }
        val asked = host.asked.size
        val late = async(Dispatchers.IO) { files.get(sales.copy(path = "/work/late.png")) }
        withTimeout(10_000) { while (host.asked.size == asked) delay(5) }
        host.files["/work/late.png"] = ByteArray(1_000)
        files.keepOnly(listOf("host-b"))
        answers.complete(Unit)
        assertTrue(late.await() is ComputerFiles.Answer.Missing)

        assertEquals(null, files.kept(sales))
        assertEquals(1_000, files.kept(there)?.length()?.toInt())
        assertEquals("nothing is asked of it any more", ComputerFiles.Answer.Missing(MediaFailure.NoAnswer), files.get(sales))
        assertEquals(1, folder().list().orEmpty().size)
    }

    @Test
    fun `a kept file is compared by its end and read again when it changed`() {
        val files = files()
        val first = Random(2).nextBytes(20_000)
        host.files[sales.path] = first
        val before = files.read(sales) as ComputerFiles.Answer.Got
        later()
        assertEquals(before, files.read(sales))
        assertEquals(listOf(0L, 15_904L), host.asked.map { it.second })

        // The same length: only its bytes tell.
        val second = Random(3).nextBytes(20_000)
        host.files[sales.path] = second
        later()
        val after = files.read(sales) as ComputerFiles.Answer.Got
        assertArrayEquals(second, bytes(after))
        assertTrue(after.version > before.version)

        host.files[sales.path] = second.copyOf(5_000)
        later()
        assertEquals(5_000, bytes(files.read(sales)).size)
    }

    @Test
    fun `without the computer a kept file still shows and another one waits`() {
        val files = files()
        host.files[sales.path] = Random(4).nextBytes(100)
        files.read(sales)
        host.away = true
        later()
        assertEquals(100, bytes(files.read(sales)).size)
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.NoAnswer), files.read(sales.copy(path = "/work/other.png")))
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.NoAnswer), files.read(sales.copy(hostId = "host-b")))
    }

    @Test
    fun `an empty or a missing file is told apart`() {
        val files = files()
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.NotFound), files.read(sales))
        host.files[sales.path] = ByteArray(0)
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.Broken), files.read(sales))
        host.files[sales.path] = ByteArray(9_000)
        assertEquals(ComputerFiles.Look.There(9_000), runBlocking { files.look(sales) })
    }

    @Test
    fun `a copy is not given out any more once the computer has a file of another length`() {
        val files = files()
        fun afterALookAt(size: Int): Long? {
            host.files[sales.path] = ByteArray(size)
            runBlocking { files.look(sales) }
            return files.kept(sales)?.length()
        }
        host.files[sales.path] = ByteArray(1_000)
        files.read(sales)
        assertEquals(1_000L, afterALookAt(1_000))
        assertEquals(null, afterALookAt(2_000))
        assertEquals("that look was in the middle of a write", 1_000L, afterALookAt(1_000))

        assertEquals(null, afterALookAt(2_000))
        host.away = true
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.NoAnswer), files.read(sales))
        host.away = false
        assertEquals("not even right after it was compared", 2_000, bytes(files.read(sales)).size)
        assertEquals(2_000L, files.kept(sales)?.length())
    }

    @Test
    fun `the oldest files make room and no name of the computer stays on the phone`() {
        val files = files(keptBytes = 2_500)
        val all = List(4) { sales.copy(path = "/work/alpha/secret-$it.png") }
        all.forEachIndexed { index, file ->
            host.files[file.path] = ByteArray(1_000) { index.toByte() }
            val kept = (files.read(file) as ComputerFiles.Answer.Got).file
            kept.setLastModified(1_000_000L * (index + 1))
        }
        assertEquals(listOf(null, null, 2, 3), all.mapIndexed { index, file -> index.takeIf { files.kept(file) != null } })
        assertFalse(File(disk.root, "media").list().orEmpty().any { "secret" in it })
    }

    @Test
    fun `the next start of the app has the files and compares them`() {
        val first = Random(5).nextBytes(20_000)
        host.files[sales.path] = first
        files().read(sales)
        val halfRead = File(folder(), "half.png.part").apply { writeBytes(ByteArray(10)) }

        val next = files()
        assertArrayEquals(first, bytes(runBlocking { next.stored(sales) }!!))
        assertEquals("nothing is asked for it", 1, host.asked.size)
        assertArrayEquals(first, bytes(next.read(sales)))
        assertEquals("only its end is read again", listOf(0L, 15_904L), host.asked.map { it.second })
        assertFalse(halfRead.exists())

        val second = Random(6).nextBytes(20_000)
        host.files[sales.path] = second
        val later = files()
        val old = runBlocking { later.stored(sales) }!!
        val new = later.read(sales) as ComputerFiles.Answer.Got
        assertArrayEquals(second, bytes(new))
        assertTrue(new.version > old.version)
    }

    @Test
    fun `a computer that was removed leaves nothing for the next start`() {
        host.files[sales.path] = ByteArray(1_000)
        files().read(sales)
        val next = files()
        runBlocking { next.keepOnly(listOf("host-b")) }
        assertEquals(null, next.kept(sales))
        assertEquals(emptyList<String>(), folder().list().orEmpty().toList())
    }

    @Test
    fun `the limit counts what an earlier run left and a file that was shown stays`() {
        val all = List(3) { sales.copy(path = "/work/alpha/$it.png") }
        all.forEach { host.files[it.path] = ByteArray(1_000) }
        all.take(2).forEachIndexed { index, file ->
            (files().read(file) as ComputerFiles.Answer.Got).file.toFile().setLastModified(1_000_000L * (index + 1))
        }
        val next = files(keptBytes = 2_500)
        runBlocking { next.stored(all[0]) }
        next.read(all[2])
        assertEquals(listOf(true, false, true), all.map { next.kept(it) != null })
    }

    private suspend fun ComputerFiles.parts(file: ComputerFile, back: suspend () -> Unit = {}) = (open(file, back) as ComputerFiles.Opened.InParts).parts

    @Test
    fun `a player reads a video where it is and is kept waiting for no other part`() = runBlocking {
        val video = Random(2).nextBytes(1_300_000)
        host.files[sales.path] = video
        val parts = files().parts(sales)

        assertEquals(1_300_000L, parts.size)
        assertArrayEquals(video.copyOfRange(0, 1_000), parts.read(0, 1_000))
        assertEquals("the first part came with its size", listOf(0L), host.asked.map { it.second })
        assertArrayEquals("the end, before the middle", video.copyOfRange(1_299_000, 1_300_000), parts.read(1_299_000, 5_000))
        assertArrayEquals("no further than one part", video.copyOfRange(131_000, 131_072), parts.read(131_000, 5_000))
        assertEquals(0, parts.read(1_300_000, 5_000)!!.size)
        assertEquals(listOf(0L, 9 * 131_072L), host.asked.map { it.second })

        parts.close()
        assertEquals("half a video is not kept", emptyList<String>(), folder().list().orEmpty().toList())
    }

    @Test
    fun `a video that was read to its end is on the phone`() = runBlocking {
        val video = Random(3).nextBytes(300_000)
        host.files[sales.path] = video
        val files = files()
        val parts = files.parts(sales)
        for (at in listOf(200_000L, 0L, 262_144L)) parts.read(at, 10)

        assertArrayEquals(video, files.kept(sales)!!.toFile().readBytes())
        assertArrayEquals("and still plays", video.copyOfRange(5, 15), parts.read(5, 10))
        parts.close()
        assertEquals(1, folder().list().orEmpty().size)
        assertTrue(files.open(sales) {} is ComputerFiles.Opened.Whole)
    }

    @Test
    fun `a video waits for its computer and ends when it is another one there`() = runBlocking {
        host.files[sales.path] = ByteArray(300_000)
        var waited = 0
        val parts = files().parts(sales) {
            waited++
            host.away = false
        }
        host.away = true
        assertEquals(10, parts.read(200_000, 10)?.size)
        assertEquals(1, waited)

        host.files[sales.path] = ByteArray(290_000)
        assertEquals(null, parts.read(270_000, 10))
        parts.close()
    }

    @Test
    fun `a video too large for the phone is not begun`() = runBlocking {
        host.files[sales.path] = ByteArray(300_000)
        val open = files(keptBytes = 200_000).open(sales) {} as ComputerFiles.Opened.Whole
        assertEquals(ComputerFiles.Answer.Missing(MediaFailure.TooLarge(300_000, 200_000)), open.answer)
    }
}
