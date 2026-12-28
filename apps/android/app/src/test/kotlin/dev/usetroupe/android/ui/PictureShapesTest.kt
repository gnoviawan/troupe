package dev.usetroupe.android.ui

import dev.usetroupe.android.feature.chat.transcript.media.ComputerFile
import java.io.File
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PictureShapesTest {
    @get:Rule
    val disk = TemporaryFolder()

    private val file by lazy { File(disk.root, "shapes") }
    private val sales = ComputerFile("host-a", "/work/alpha/sales.png").address

    @Test
    fun `a shape is known again after the app was closed`() = runTest {
        PictureShapes(file).run {
            set(sales, 1.5f)
            set(sales, 0.75f)
            settled()
        }
        val later = PictureShapes(file).also { it.settled() }
        assertEquals(0.75f, later[sales])
        assertNull(later["https://example.test/other.png"])
        assertFalse("no path is written down", "sales" in file.readText())
    }

    @Test
    fun `a data url stays in memory and a broken file is no trouble`() = runTest {
        file.writeText("nonsense\nabc -1\nabc x\n")
        val shapes = PictureShapes(file).also { it.settled() }
        shapes["data:image/png;base64,AAAA"] = 2f
        shapes.settled()
        assertEquals(2f, shapes["data:image/png;base64,AAAA"])
        assertFalse("data" in file.readText())
    }

    @Test
    fun `the file does not grow without end`() = runTest {
        file.writeText((1..2_500).joinToString("") { "key$it 1.0\n" })
        PictureShapes(file).settled()
        val lines = file.readLines()
        assertEquals(1_000, lines.size)
        assertTrue(lines.last().startsWith("key2500 "))
    }
}
