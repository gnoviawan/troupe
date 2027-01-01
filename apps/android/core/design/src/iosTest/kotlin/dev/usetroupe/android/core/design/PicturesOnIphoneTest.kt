package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.unit.IntSize
import kotlin.math.abs
import kotlin.math.sqrt
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.cinterop.ByteVar
import kotlinx.cinterop.interpretCPointer
import kotlinx.cinterop.readBytes
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.jetbrains.skia.Paint
import org.jetbrains.skia.Rect
import platform.CoreFoundation.CFDataCreateMutable
import platform.CoreFoundation.CFDataGetBytePtr
import platform.CoreFoundation.CFDataGetLength
import platform.CoreFoundation.CFDictionaryRef
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFStringRef
import platform.CoreGraphics.CGBitmapContextCreate
import platform.CoreGraphics.CGBitmapContextCreateImage
import platform.CoreGraphics.CGColorSpaceCreateDeviceRGB
import platform.CoreGraphics.CGImageAlphaInfo
import platform.CoreGraphics.kCGBitmapByteOrder32Little
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSFileManager
import platform.Foundation.NSNumber
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSUUID
import platform.ImageIO.CGImageDestinationAddImage
import platform.ImageIO.CGImageDestinationCreateWithData
import platform.ImageIO.CGImageDestinationFinalize

/** As much of a file as the app has when it asks for the shape of a picture. */
private const val HEAD_BYTES = 64 * 1024

/** A JPEG in many scans, each finer than the one before. */
private const val PROGRESSIVE = "progressive JPEG"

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

    /** The app has room for 600 MB, and the loader unpacks two at a time. */
    @Test
    fun theLargestPictureOfEachKindFitsInMemoryAndALargerOneIsRefused() {
        val side = sqrt(MOST_PIXELS.toDouble()).toInt()
        for ((type, isStreamed) in listOf("public.png" to true, "public.jpeg" to true, PROGRESSIVE to false, "org.webmproject.webp" to false, "com.compuserve.gif" to false, "public.heic" to false)) {
            val file = painted(side, side, type)
            if (file == null) {
                println("this system writes no $type")
                continue
            }
            for (small in listOf(1024, 2048)) {
                val (picture, peak) = memoryOf { decodePicture(file, small) }
                println("$type of $side x $side and ${file.size shr 10} KB, at $small: at most ${peak shr 20} MB")
                assertEquals(small to small, assertNotNull(picture, type).let { it.width to it.height })
                assertTrue(peak < 600L shl 20, "$type at $small took ${peak shr 20} MB")
            }
            val larger = assertNotNull(painted(side + 1, side, type))
            assertEquals(!isStreamed, isTooLargeToUnpack(larger), type)
            assertEquals(isStreamed, decodePicture(larger, 1024) != null, type)
            if (type == "public.jpeg") {
                val frame = larger.indexOfMarker(0xC0)
                assertTrue(isTooLargeToUnpack(larger.copyOf().also { it[frame + 1] = 0xC2.toByte() }), "the same, called progressive")
                val scan = larger.indexOfMarker(0xDA)
                assertTrue(isTooLargeToUnpack(larger.copyOf().also { it[scan + 4] = 1 }), "the same, with one colour in its first scan")
            }
        }
    }

    @Test
    fun whatIsNoPictureIsNotTooLarge() = assertFalse(isTooLargeToUnpack("words".encodeToByteArray()))

    private fun ByteArray.indexOfMarker(marker: Int): Int = (0 until size - 1).first { this[it] == 0xFF.toByte() && this[it + 1] == marker.toByte() }

    /** A thousand bars of any colour, as a file of that type. Null where this system cannot write one. */
    private fun painted(width: Int, height: Int, type: String): ByteArray? {
        val bitmap = Bitmap().apply { allocN32Pixels(width, height, opaque = true) }
        try {
            val colours = Random(1)
            Canvas(bitmap).apply {
                clear(0xFFFFFFFF.toInt())
                repeat(1000) { drawRect(Rect.makeXYWH(0f, it * height / 1000f, width * colours.nextFloat(), height / 1000f), Paint().apply { color = colours.nextInt() or (0xFF shl 24) }) }
            }
            if (type == "org.webmproject.webp") return Image.makeFromBitmap(bitmap).encodeToData(EncodedImageFormat.WEBP)?.bytes
            if (type != PROGRESSIVE) return written(bitmap, type)
            val says = CFBridgingRetain(mapOf("{JFIF}" to mapOf("IsProgressive" to NSNumber(bool = true)))) as CFDictionaryRef?
            return written(bitmap, "public.jpeg", says).also { CFRelease(says) }?.takeIf { file -> file.take(HEAD_BYTES).windowed(2).any { it[0] == 0xFF.toByte() && it[1] == 0xC2.toByte() } }
        } finally {
            bitmap.close()
        }
    }

    private fun written(bitmap: Bitmap, type: String, says: CFDictionaryRef? = null): ByteArray? {
        val pixels = assertNotNull(bitmap.peekPixels())
        val space = CGColorSpaceCreateDeviceRGB()
        val order = CGImageAlphaInfo.kCGImageAlphaNoneSkipFirst.value or kCGBitmapByteOrder32Little
        val canvas = CGBitmapContextCreate(interpretCPointer<ByteVar>(pixels.addr), bitmap.width.toULong(), bitmap.height.toULong(), 8u, pixels.rowBytes.toULong(), space, order)
        val image = CGBitmapContextCreateImage(canvas)
        val data = CFDataCreateMutable(null, 0)
        val name = CFBridgingRetain(type) as CFStringRef?
        val file = CGImageDestinationCreateWithData(data, name, 1u, null)
        try {
            if (file == null) return null
            CGImageDestinationAddImage(file, image, says)
            if (!CGImageDestinationFinalize(file)) return null
            return CFDataGetBytePtr(data)?.readBytes(CFDataGetLength(data).toInt())
        } finally {
            listOf(file, name, data, image, canvas, space).forEach { if (it != null) CFRelease(it) }
        }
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
