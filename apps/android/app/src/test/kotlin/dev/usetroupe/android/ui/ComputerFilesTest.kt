package dev.usetroupe.android.ui

import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import dev.usetroupe.android.feature.chat.transcript.media.MediaFailure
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

    private fun files(keptBytes: Long = 10_000_000) =
        ComputerFiles(File(disk.root, "media"), keptBytes, nanos = { now }) { id -> host.api.takeIf { id == "host-a" } }

    private fun ComputerFiles.read(file: ComputerFile) = runBlocking { get(file) }

    private fun bytes(answer: ComputerFiles.Answer) = (answer as ComputerFiles.Answer.Got).file.readBytes()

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
        assertEquals(listOf(0L, 524_288L, 1_048_576L), host.asked.map { it.second })
        assertEquals(listOf(524_288L to 1_300_000L, 1_048_576L to 1_300_000L, 1_300_000L to 1_300_000L), steps)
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
    fun `the next start of the app begins empty`() {
        host.files[sales.path] = ByteArray(1_000)
        files().read(sales)
        val next = files()
        assertEquals(null, next.kept(sales))
        next.read(sales.copy(path = "/work/none.png"))
        assertEquals(emptyList<String>(), File(disk.root, "media").list().orEmpty().toList())
    }
}
