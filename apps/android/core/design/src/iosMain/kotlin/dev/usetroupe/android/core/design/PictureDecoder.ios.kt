package dev.usetroupe.android.core.design

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asComposeImageBitmap
import androidx.compose.ui.unit.IntSize
import kotlin.io.encoding.Base64
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.ptr
import kotlinx.cinterop.reinterpret
import kotlinx.cinterop.usePinned
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorSpace
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.ImageInfo
import platform.CoreFoundation.CFDataCreate
import platform.CoreFoundation.CFDictionaryAddValue
import platform.CoreFoundation.CFDictionaryCreateMutable
import platform.CoreFoundation.CFDictionaryRef
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFRetain
import platform.CoreFoundation.CFStringRef
import platform.CoreFoundation.kCFTypeDictionaryKeyCallBacks
import platform.CoreFoundation.kCFTypeDictionaryValueCallBacks
import platform.CoreGraphics.CGBitmapContextCreate
import platform.CoreGraphics.CGColorSpaceCreateWithName
import platform.CoreGraphics.CGColorSpaceRelease
import platform.CoreGraphics.CGContextDrawImage
import platform.CoreGraphics.CGContextRelease
import platform.CoreGraphics.CGImageAlphaInfo
import platform.CoreGraphics.CGImageGetHeight
import platform.CoreGraphics.CGImageGetWidth
import platform.CoreGraphics.CGImageRef
import platform.CoreGraphics.CGImageRelease
import platform.CoreGraphics.CGRectMake
import platform.CoreGraphics.kCGColorSpaceSRGB
import platform.Foundation.CFBridgingRelease
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSNumber
import platform.ImageIO.CGImageSourceCopyPropertiesAtIndex
import platform.ImageIO.CGImageSourceCreateIncremental
import platform.ImageIO.CGImageSourceCreateThumbnailAtIndex
import platform.ImageIO.CGImageSourceCreateWithData
import platform.ImageIO.CGImageSourceGetType
import platform.ImageIO.CGImageSourceRef
import platform.ImageIO.CGImageSourceUpdateData
import platform.ImageIO.kCGImageSourceCreateThumbnailFromImageAlways
import platform.ImageIO.kCGImageSourceCreateThumbnailWithTransform
import platform.ImageIO.kCGImageSourceThumbnailMaxPixelSize

/** A drawing runs to its end here, with up to six layers ([skiaSvg]): 25 MB at this size, 100 MB at twice that. */
internal actual val mostSvgPx = 1024

/** Whole, 64 million pixels take 256 MB, and a small file can name many more. A photo of a phone has at most 50 million, or is a JPEG. */
internal const val MOST_PIXELS = 64_000_000L

/** ImageIO makes these small while it reads them: 64 million pixels took 30 MB. */
internal const val MOST_STREAMED_PIXELS = 4 * MOST_PIXELS

/** With more than 8 bits a colour a pixel takes twice as much. The finest photo of an iPhone takes 390 MB like that. */
private const val MOST_WHOLE_BYTES = 400_000_000L

/** Whether the lines come once and from top to bottom. Else they have to be gathered whole first. Byte 28 of a PNG says it. */
private fun ByteArray.isStreamed(type: String?): Boolean = when (type) {
    "public.jpeg" -> isJpegOfOneScan()
    "public.png" -> getOrNull(28) == 0.toByte()
    else -> false
}

/** A progressive JPEG comes in many scans, and a plain one may come in one for each colour. */
private fun ByteArray.isJpegOfOneScan(): Boolean {
    fun byte(at: Int) = (getOrNull(at) ?: 0).toInt() and 0xFF
    var colours = 0
    var at = 2
    while (at < size && byte(at) == 0xFF) {
        when (byte(at + 1)) {
            // Bytes that only fill.
            0xFF -> {
                at++
                continue
            }
            0xC0, 0xC1 -> colours = byte(at + 9)
            // The start of every other kind of frame. C4, C8 and CC are none.
            0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF -> return false
            0xDA -> return colours > 0 && byte(at + 4) == colours
        }
        at += 2 + (byte(at + 2) shl 8) + byte(at + 3)
    }
    return false
}

internal actual fun pictureSize(head: ByteArray): IntSize? = (head.asPicture(read = ::pictureWords) ?: head.asPicture(whole = false, ::pictureWords))?.size

/** What a picture says of itself before it is unpacked. [size] is as it stands upright, [orientation] how it lies in the file, [depth] the bits of a colour. */
internal class PictureWords(val size: IntSize, val orientation: Int, val hasPlace: Boolean, val depth: Int)

internal fun pictureWords(source: CGImageSourceRef): PictureWords? {
    val says = CGImageSourceCopyPropertiesAtIndex(source, 0u, null)?.let { CFBridgingRelease(it) as? Map<*, *> } ?: return null
    fun number(name: String) = (says[name] as? NSNumber)?.intValue ?: 0
    val width = number("PixelWidth")
    val height = number("PixelHeight")
    if (width <= 0 || height <= 0) return null
    // A camera held upright writes a picture that lies on its side and says so.
    val orientation = number("Orientation")
    return PictureWords(if (orientation >= 5) IntSize(height, width) else IntSize(width, height), orientation, hasPlace = "{GPS}" in says, depth = number("Depth"))
}

actual fun isTooLargeToUnpack(bytes: ByteArray): Boolean = bytes.asPicture { bytes.isTooLarge(it) } == true

/** Null when it does not say its size. */
private fun ByteArray.isTooLarge(source: CGImageSourceRef): Boolean? = pictureWords(source)?.isTooLarge(this, source.type)

/** [start] is the file from its first byte. What is not in it counts as the kind that has to be whole. */
internal fun PictureWords.isTooLarge(start: ByteArray, type: String?): Boolean {
    val pixels = size.width.toLong() * size.height
    return if (start.isStreamed(type)) pixels > MOST_STREAMED_PIXELS else pixels > MOST_PIXELS || pixels * (if (depth > 8) 8 else 4) > MOST_WHOLE_BYTES
}

internal val CGImageSourceRef.type: String? get() = CGImageSourceGetType(this)?.let { CFBridgingRelease(CFRetain(it)) as? String }

/** ImageIO reads what the phone's own photos are in, HEIC too, and makes them small while it unpacks them. */
actual fun decodeSampledImage(bytes: ByteArray, maxPx: Int): ImageBitmap? = bytes.asPicture { source ->
    if (bytes.isTooLarge(source) != false) return@asPicture null
    source.smallImage(maxPx)?.let { drawn -> bitmapOf(drawn).also { CGImageRelease(drawn) } }
}

/** The picture upright and at most [maxPx] on its long edge. Whoever asks releases it. */
internal fun CGImageSourceRef.smallImage(maxPx: Int): CGImageRef? = withOptions(
    kCGImageSourceCreateThumbnailFromImageAlways to NSNumber(bool = true),
    kCGImageSourceCreateThumbnailWithTransform to NSNumber(bool = true),
    kCGImageSourceThumbnailMaxPixelSize to NSNumber(int = maxPx),
) { options -> CGImageSourceCreateThumbnailAtIndex(this, 0u, options) }

/** [use] with these [pairs] as Core Foundation takes them. */
internal fun <T> withOptions(vararg pairs: Pair<CFStringRef?, NSNumber>, use: (CFDictionaryRef?) -> T): T {
    val options = CFDictionaryCreateMutable(null, pairs.size.toLong(), kCFTypeDictionaryKeyCallBacks.ptr, kCFTypeDictionaryValueCallBacks.ptr)
    for ((name, value) in pairs) {
        val kept = CFBridgingRetain(value)
        CFDictionaryAddValue(options, name, kept)
        CFRelease(kept)
    }
    return try {
        use(options)
    } finally {
        CFRelease(options)
    }
}

/** @param whole false for the start of a file, which ImageIO reads another way */
private fun <T> ByteArray.asPicture(whole: Boolean = true, read: (CGImageSourceRef) -> T?): T? {
    if (isEmpty()) return null
    val data = usePinned { CFDataCreate(null, it.addressOf(0).reinterpret(), size.toLong()) } ?: return null
    val source = if (whole) CGImageSourceCreateWithData(data, null) else CGImageSourceCreateIncremental(null).also { CGImageSourceUpdateData(it, data, false) }
    CFRelease(data)
    source ?: return null
    return try {
        read(source)
    } finally {
        CFRelease(source)
    }
}

private fun bitmapOf(image: CGImageRef): ImageBitmap? {
    val width = CGImageGetWidth(image).toInt()
    val height = CGImageGetHeight(image).toInt()
    if (width == 0 || height == 0) return null
    val pixels = ByteArray(width * height * 4)
    pixels.usePinned {
        val space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB)
        val canvas = CGBitmapContextCreate(it.addressOf(0), width.toULong(), height.toULong(), 8u, (width * 4).toULong(), space, CGImageAlphaInfo.kCGImageAlphaPremultipliedLast.value)
        CGContextDrawImage(canvas, CGRectMake(0.0, 0.0, width.toDouble(), height.toDouble()), image)
        CGContextRelease(canvas)
        CGColorSpaceRelease(space)
    }
    val bitmap = Bitmap()
    if (!bitmap.installPixels(ImageInfo(width, height, ColorType.RGBA_8888, ColorAlphaType.PREMUL, ColorSpace.sRGB), pixels, width * 4)) return null
    return bitmap.setImmutable().asComposeImageBitmap()
}

internal actual fun decodeMimeBase64(text: String): ByteArray? = try {
    Base64.Mime.withPadding(Base64.PaddingOption.PRESENT_OPTIONAL).decode(text)
} catch (_: IllegalArgumentException) {
    null
}
