package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.unit.IntSize
import kotlin.io.encoding.Base64
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.usePinned
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Color
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.IRect
import org.jetbrains.skia.Image
import platform.CoreFoundation.CFRelease
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSData
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.Foundation.create
import platform.Foundation.writeToURL
import platform.ImageIO.CGImageDestinationAddImageFromSource
import platform.ImageIO.CGImageDestinationCreateWithURL
import platform.ImageIO.CGImageDestinationFinalize
import platform.ImageIO.CGImageSourceCreateWithURL

class PictureFileTest {
    private val folder = NSURL.fileURLWithPath("${NSTemporaryDirectory()}pictures-${NSUUID().UUIDString}", isDirectory = true)
        .also { NSFileManager.defaultManager.createDirectoryAtURL(it, withIntermediateDirectories = true, attributes = null, error = null) }

    @AfterTest
    fun clean() {
        NSFileManager.defaultManager.removeItemAtURL(folder, error = null)
    }

    /** Red on the left, blue on the right. */
    private fun png(width: Int, height: Int): NSURL {
        val bitmap = Bitmap().apply {
            allocN32Pixels(width, height)
            erase(Color.RED)
            erase(Color.BLUE, IRect.makeXYWH(width / 2, 0, width - width / 2, height))
        }
        return save("drawn.png", assertNotNull(Image.makeFromBitmap(bitmap).encodeToData(EncodedImageFormat.PNG)).bytes)
    }

    private fun save(name: String, bytes: ByteArray): NSURL {
        val file = assertNotNull(folder.URLByAppendingPathComponent(name))
        assertTrue(bytes.usePinned { NSData.create(bytes = it.addressOf(0), length = bytes.size.toULong()) }.writeToURL(file, atomically = false))
        return file
    }

    /** [from] as the camera of a phone would have written it. */
    private fun photo(from: NSURL, type: String, orientation: Int, place: Boolean): NSURL {
        val to = assertNotNull(folder.URLByAppendingPathComponent("photo"))
        val says = buildMap<Any?, Any?> {
            put("Orientation", orientation)
            if (place) put("{GPS}", mapOf<Any?, Any?>("Latitude" to 52.5, "LatitudeRef" to "N", "Longitude" to 13.4, "LongitudeRef" to "E"))
        }
        val held = listOf(from, to, type, says).map { CFBridgingRetain(it) }
        val source = CGImageSourceCreateWithURL(held[0]?.reinterpret(), null)
        val writer = assertNotNull(CGImageDestinationCreateWithURL(held[1]?.reinterpret(), held[2]?.reinterpret(), 1u, null), "this phone writes no $type")
        CGImageDestinationAddImageFromSource(writer, source, 0u, held[3]?.reinterpret())
        assertTrue(CGImageDestinationFinalize(writer), "$type was not written")
        listOf(source, writer).plus(held).forEach(::CFRelease)
        return to
    }

    @Test
    fun aPhotoOfThePhoneBecomesASmallUprightJpeg() {
        // Turned by a quarter to the right, as a phone held upright writes it: what was left is then on top.
        val photo = assertNotNull(PictureFile.at(photo(png(800, 400), "public.heic", orientation = 6, place = true)))
        assertEquals(IntSize(400, 800) to "image/x-unknown", photo.size to photo.mime)
        assertFalse(photo.plain)

        val jpeg = assertNotNull(photo.jpeg(maxEdge = 200, quality = 85))
        assertEquals(listOf(0xFF, 0xD8, 0xFF), jpeg.take(3).map { it.toInt() and 0xFF })
        val sent = assertNotNull(PictureFile.at(save("sent.jpg", jpeg)))
        assertEquals(IntSize(100, 200) to "image/jpeg", sent.size to sent.mime)
        assertTrue(sent.plain, "it still says where it was taken, or lies on its side")
        val pixels = assertNotNull(decodeSampledImage(jpeg, 200)).toPixelMap()
        assertTrue(pixels[50, 20].red > 0.9f && pixels[50, 20].blue < 0.1f, "the top is ${pixels[50, 20]}")
        assertTrue(pixels[50, 180].blue > 0.9f && pixels[50, 180].red < 0.1f, "the bottom is ${pixels[50, 180]}")
    }

    @Test
    fun aPlaceAloneIsReasonEnoughToWriteItAnew() {
        assertTrue(assertNotNull(PictureFile.at(photo(png(80, 40), "public.jpeg", orientation = 1, place = false))).plain)
        assertFalse(assertNotNull(PictureFile.at(photo(png(80, 40), "public.jpeg", orientation = 1, place = true))).plain)
    }

    @Test
    fun whatIsNoPictureOrFarTooLargeIsNone() {
        assertNull(PictureFile.at(save("words.jpg", "not a jpeg".encodeToByteArray())))
        assertNull(PictureFile.at(assertNotNull(folder.URLByAppendingPathComponent("nothing.jpg"))))
        // 26 bytes that name 16384 by 16384 pixels.
        val large = Base64.decode("UklGRhgAAABXRUJQVlA4TAwAAAAv////H6hZ/wvQ/wA=")
        assertNull(PictureFile.at(save("large.webp", large)))
    }

    @Test
    fun aPictureCountsByWhatItTakesUnpacked() {
        fun fits(width: Int, height: Int, depth: Int) = !PictureWords(IntSize(width, height), orientation = 1, hasPlace = false, depth).isTooLarge(byteArrayOf(), "public.heic")
        assertTrue(fits(8064, 6048, 8), "the finest photo of an iPhone")
        assertTrue(fits(8064, 6048, 10), "and one with more colours")
        assertTrue(fits(16_382, 3_628, 8), "a panorama")
        assertFalse(fits(12_000, 9_000, 8))
        assertFalse(fits(8_000, 8_000, 16))
    }

    @Test
    fun aPictureSaysHowDeepItsColoursAre() {
        // One black dot of 16 bits a colour.
        val deep = Base64.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABEAIAAADA54+dAAAAC0lEQVR42mNgAAMAAAcAASEi2xMAAAAASUVORK5CYII=")
        assertEquals(listOf(16, 8), listOf(save("deep.png", deep), png(4, 4)).map { it.asPicture(::pictureWords)?.depth })
    }
}
