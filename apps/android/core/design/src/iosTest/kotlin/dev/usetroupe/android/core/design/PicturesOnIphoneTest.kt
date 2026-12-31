package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.unit.IntSize
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image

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
        val png = file(800, 400, EncodedImageFormat.PNG)
        assertEquals(IntSize(800, 400), pictureSize(png))
        assertEquals(2f, pictureRatio(png.copyOf(64)))
    }

    @Test
    fun whatIsNoPictureIsNone() {
        assertNull(decodeSampledImage(byteArrayOf(1, 2, 3), 64))
        assertNull(decodeSampledImage(ByteArray(0), 64))
        assertNull(pictureSize("words".encodeToByteArray()))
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
