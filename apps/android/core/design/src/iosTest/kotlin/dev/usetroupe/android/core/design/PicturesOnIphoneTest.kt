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
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.interpretCPointer
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.usePinned
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.Canvas
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.jetbrains.skia.Paint
import org.jetbrains.skia.Rect
import platform.CoreFoundation.CFDataCreateMutable
import platform.CoreFoundation.CFDataGetBytePtr
import platform.CoreFoundation.CFDataGetLength
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFStringRef
import platform.CoreGraphics.CGBitmapContextCreate
import platform.CoreGraphics.CGBitmapContextCreateImage
import platform.CoreGraphics.CGColorSpaceCreateDeviceRGB
import platform.CoreGraphics.CGImageAlphaInfo
import platform.CoreGraphics.kCGBitmapByteOrder32Little
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSData
import platform.Foundation.NSFileManager
import platform.Foundation.NSTemporaryDirectory
import platform.Foundation.NSURL
import platform.Foundation.NSUUID
import platform.Foundation.create
import platform.ImageIO.CGImageDestinationAddImage
import platform.ImageIO.CGImageDestinationCreateWithData
import platform.ImageIO.CGImageDestinationFinalize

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

    /** A kind of picture file, and the most pixels the app shows of it: null where this test makes none that large. */
    private class Kind(val name: String, val most: Long?, val file: (width: Int, height: Int) -> ByteArray?)

    private val kinds = listOf(
        Kind("PNG", null) { width, height -> painted(width, height, "public.png") },
        Kind("JPEG", null) { width, height -> painted(width, height, "public.jpeg") },
        Kind("JPEG of one scan", MOST_STREAMED_PIXELS) { width, height -> flatJpeg(width, height, progressive = false, listOf(listOf(1, 2, 3))) },
        Kind("JPEG with a scan for each colour", MOST_PIXELS) { width, height -> flatJpeg(width, height, progressive = false, listOf(listOf(1), listOf(2), listOf(3))) },
        Kind("progressive JPEG", MOST_PIXELS) { width, height -> flatJpeg(width, height, progressive = true, listOf(listOf(1, 2, 3))) },
        Kind("progressive JPEG of four colours", MOST_PIXELS) { width, height -> flatJpeg(width, height, progressive = true, listOf(listOf(1, 2, 3, 4))) },
        Kind("WebP", MOST_PIXELS) { width, height -> painted(width, height, "org.webmproject.webp") },
        Kind("GIF", MOST_PIXELS) { width, height -> painted(width, height, "com.compuserve.gif") },
        Kind("HEIC", MOST_PIXELS) { width, height -> painted(width, height, "public.heic") },
    )

    /** The app has room for that much, and the loader unpacks two at a time. */
    @Test
    fun theLargestPictureOfEachKindFitsInMemoryAndALargerOneIsRefused() {
        val room = 600L
        val wrong = mutableListOf<String>()
        fun says(line: String, isRight: Boolean) {
            println(line)
            if (!isRight) wrong += line
        }
        for (kind in kinds) {
            val side = sqrt((kind.most ?: MOST_PIXELS).toDouble()).toInt()
            val file = kind.file(side, side)
            if (file == null) {
                println("${kind.name}: this system writes none")
                continue
            }
            for (small in listOf(1024, 2048)) {
                val (picture, peak) = memoryOf { decodePicture(file, small) }
                val drawn = picture?.let { "${it.width} x ${it.height}" }
                says("${kind.name}, $side x $side, ${file.size shr 10} KB, drawn as $drawn: ${peak shr 20} MB, and the app has room for $room", drawn == "$small x $small" && peak shr 20 < room)
            }
            if (kind.most == null) continue
            val larger = assertNotNull(kind.file(side + 1, side))
            val isRefused = isTooLargeToUnpack(larger) && decodePicture(larger, 1024) == null
            says("${kind.name}, ${side + 1} x $side, which says ${pictureSize(larger)}: ${if (isRefused) "refused" else "not refused"} as too large", isRefused)
        }
        assertTrue(wrong.isEmpty(), wrong.joinToString("\n"))
    }

    /** What a person picks for a message is read from a file. */
    @Test
    fun aPickedFileHasTheSameLimits() {
        val path = "${NSTemporaryDirectory()}picked-${NSUUID().UUIDString}"
        val width = (MOST_PIXELS / 8_000).toInt() + 1
        try {
            for ((progressive, isTaken) in listOf(false to true, true to false)) {
                val file = flatJpeg(width, 8_000, progressive, listOf(listOf(1, 2, 3)))
                assertTrue(NSFileManager.defaultManager.createFileAtPath(path, file.usePinned { NSData.create(bytes = it.addressOf(0), length = file.size.toULong()) }, attributes = null))
                assertEquals(isTaken, PictureFile.at(NSURL.fileURLWithPath(path)) != null, "progressive is $progressive")
            }
        } finally {
            NSFileManager.defaultManager.removeItemAtPath(path, null)
        }
    }

    @Test
    fun whatIsNoPictureIsNotTooLarge() = assertFalse(isTooLargeToUnpack("words".encodeToByteArray()))

    /**
     * A JPEG of one colour in every pixel, by hand, since ImageIO chooses the kind it writes. [scans] has the colours of
     * each scan. Every block is one or two bits that are 0.
     */
    private fun flatJpeg(width: Int, height: Int, progressive: Boolean, scans: List<List<Int>>): ByteArray {
        val colours = scans.flatten().sorted()
        val blocks = ((width + 7) / 8) * ((height + 7) / 8)
        fun two(number: Int) = listOf(number shr 8, number and 0xFF)
        fun part(marker: Int, body: List<Int>) = (listOf(0xFF, marker) + two(body.size + 2) + body).map { it.toByte() }.toByteArray()
        fun scan(of: List<Int>, from: Int, to: Int, bits: Int) =
            part(0xDA, listOf(of.size) + of.flatMap { listOf(it, 0) } + listOf(from, to, 0)) + ByteArray((blocks * of.size * bits + 7) / 8)
        fun codes(table: Int) = part(0xC4, listOf(table, 1) + List(16) { 0 })
        val name = if (colours.size == 4) part(0xEE, "Adobe".map { it.code } + listOf(0, 100, 0, 0, 0, 0, 0)) else part(0xE0, "JFIF".map { it.code } + listOf(0, 1, 1, 0, 0, 1, 0, 1, 0, 0))
        val frame = part(if (progressive) 0xC2 else 0xC0, listOf(8) + two(height) + two(width) + colours.size + colours.flatMap { listOf(it, 0x11, 0) })
        val parts = listOf(part(0xDB, listOf(0) + List(64) { 1 }), frame, codes(0x00), codes(0x10)) +
            (if (progressive) scans.map { scan(it, 0, 0, bits = 1) } + colours.map { scan(listOf(it), 1, 63, bits = 1) } else scans.map { scan(it, 0, 63, bits = 2) })
        return parts.fold(byteArrayOf(-1, 0xD8.toByte()) + name) { file, part -> file + part } + byteArrayOf(-1, 0xD9.toByte())
    }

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
            return written(bitmap, type)
        } finally {
            bitmap.close()
        }
    }

    private fun written(bitmap: Bitmap, type: String): ByteArray? {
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
            CGImageDestinationAddImage(file, image, null)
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
