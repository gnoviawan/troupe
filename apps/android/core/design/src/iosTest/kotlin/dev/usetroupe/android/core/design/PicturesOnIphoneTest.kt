package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.unit.IntSize
import kotlin.io.encoding.Base64
import kotlin.math.abs
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID

/** As much of a file as the app has when it asks for the shape of a picture. */
private const val HEAD_BYTES = 64 * 1024

class PicturesOnIphoneTest {
    private fun file(width: Int, height: Int, format: EncodedImageFormat): ByteArray {
        val bitmap = Bitmap().apply {
            allocN32Pixels(width, height)
            erase(0xFFFF6600.toInt())
        }
        return assertNotNull(Image.makeFromBitmap(bitmap).encodeToData(format)).bytes
    }

    @Test
    fun aBigPictureIsMadeSmallAndASmallOneStays() {
        for (format in listOf(EncodedImageFormat.PNG, EncodedImageFormat.JPEG)) {
            val big = assertNotNull(decodeSampledImage(file(800, 400, format), 200))
            assertEquals(200 to 100, big.width to big.height)
            val middle = big.toPixelMap()[100, 50]
            assertTrue(abs(middle.red - 1f) < 0.03f && abs(middle.green - 0.4f) < 0.03f && middle.blue < 0.03f, "$format: $middle")
            val small = assertNotNull(decodeSampledImage(file(20, 10, format), 200))
            assertEquals(20 to 10, small.width to small.height)
        }
    }

    @Test
    fun theFirstBytesSayTheSize() {
        for (format in listOf(EncodedImageFormat.PNG, EncodedImageFormat.JPEG)) {
            // Nothing in it repeats, so the file is longer than what the app asks with.
            val bitmap = Bitmap().apply { allocN32Pixels(800, 400) }
            val pixels = Random(1).nextBytes(800 * 400 * 4).also { bytes -> for (i in 3 until bytes.size step 4) bytes[i] = -1 }
            bitmap.installPixels(pixels)
            val file = assertNotNull(Image.makeFromBitmap(bitmap).encodeToData(format)).bytes
            assertTrue(file.size > 2 * HEAD_BYTES, "$format has ${file.size} bytes")
            assertEquals(IntSize(800, 400), pictureSize(file), "$format")
            assertEquals(2f, pictureRatio(file.copyOf(HEAD_BYTES)), "the start of $format")
        }
    }

    @Test
    fun anSvgIsNotDrawnAtTheSizeOfAPhoto() {
        val svg = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 20 10'><rect width='20' height='10'/></svg>"
        val drawn = assertNotNull(decodePicture(svg.encodeToByteArray(), 2048))
        assertEquals(1024 to 512, drawn.width to drawn.height)
    }

    /** What an icon may not do, a picture in a reply may not either. */
    @Test
    fun anSvgFromAReplyKeepsToTheLimitsOfAnIcon() {
        fun reply(body: String) = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'>$body</svg>".encodeToByteArray()
        val curve = "<path fill='none' stroke='#f00' d='M0 0S32 0 32 32'/>"
        assertNotNull(decodePicture(reply(curve), 2048))
        assertNull(decodePicture(reply("<g transform='scale(1e6)'>$curve</g>"), 2048), "a drawing far larger than its picture")

        val folder = "${NSTemporaryDirectory()}svg-notes-${NSUUID().UUIDString}"
        val files = NSFileManager.defaultManager
        val before = SvgNotes.ofApp
        try {
            SvgNotes(folder)
            val hash = SvgNotes.hashOf(reply(curve).decodeToString())
            for (start in 1..2) files.createFileAtPath("$folder/$hash.$start.note", contents = null, attributes = null)
            SvgNotes.ofApp = SvgNotes(folder)
            assertNull(decodePicture(reply(curve), 2048), "the app ended twice while it drew this one")
        } finally {
            SvgNotes.ofApp = before
            files.removeItemAtPath(folder, null)
        }
    }

    @Test
    fun whatIsNoPictureIsNone() {
        assertNull(decodeSampledImage(byteArrayOf(1, 2, 3), 64))
        assertNull(decodeSampledImage(ByteArray(0), 64))
        assertNull(pictureSize("words".encodeToByteArray()))
    }

    /** Whole, each takes 256 MB. The app has room for that once, and the loader unpacks two at a time. */
    @Test
    fun theLargestPictureOfAReplyFitsInMemory() {
        val files = listOf(EncodedImageFormat.PNG, EncodedImageFormat.JPEG).associateWith { file(8000, 8000, it) } + (EncodedImageFormat.WEBP to solidWebp(8000, 8000))
        for ((format, file) in files) {
            for (side in listOf(1024, 2048)) {
                val (picture, peak) = memoryOf { decodePicture(file, side) }
                println("a $format of 8000 x 8000 at $side took at most ${peak shr 20} MB")
                assertEquals(side to side, assertNotNull(picture, "$format").let { it.width to it.height })
                assertTrue(peak < 400L shl 20, "$format at $side took ${peak shr 20} MB")
            }
        }
    }

    @Test
    fun aPictureOfAGigabyteIsRefused() {
        assertNotNull(decodePicture(solidWebp(4000, 3000), 1024))
        assertNull(decodePicture(solidWebp(16_384, 16_384), 1024))
    }

    /** One colour: 32 bytes at any size. */
    private fun solidWebp(width: Int, height: Int): ByteArray {
        val file = Base64.decode("UklGRhgAAABXRUJQVlA4TAwAAAAv////H6hZ/wvQ/wA=")
        val sides = (width - 1) or ((height - 1) shl 14) or (1 shl 28)
        repeat(4) { file[21 + it] = (sides shr (8 * it)).toByte() }
        return file
    }

    /** 32 bytes can name a picture of a gigabyte. */
    @Test
    fun anIconOfAGigabyteIsRefused() {
        assertNull(drawIcon("data:image/webp;base64,UklGRhgAAABXRUJQVlA4TAwAAAAv////H6hZ/wvQ/wA=", 96, TroupeColors.Dark))
        assertNotNull(drawIcon("data:image/webp;base64,UklGRhgAAABXRUJQVlA4TAwAAAAvP8APEKhZ/wvQ/wA=", 96, TroupeColors.Dark))
    }

    @Test
    fun aBlackMarkOnNothingStandsOnALightTileInTheDark() {
        val mark = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><circle cx='16' cy='16' r='8' fill='%23000'/></svg>"
        assertEquals(TroupeColors.Dark.foreground, drawIcon(mark, 96, TroupeColors.Dark)?.ground)
        assertEquals(TroupeColors.Light.muted, drawIcon(mark, 96, TroupeColors.Light)?.ground)
    }

    @Test
    fun theLetterIsTheFirstOneAPersonReads() {
        assertEquals("W", projectLetter("  web"))
        assertEquals("U\u0308", projectLetter("u\u0308ber"))
        assertEquals("\uD83D\uDE80", projectLetter("\uD83D\uDE80 launch"))
        assertEquals("?", projectLetter(" "))
    }

    @Test
    fun aPictureOfNothingIsNotSeen() {
        assertEquals(false, assertNotNull(readSvg("<svg viewBox='0 0 9 9'/>")?.draw(9, 9)).isSeenOn(Color.White))
    }
}
