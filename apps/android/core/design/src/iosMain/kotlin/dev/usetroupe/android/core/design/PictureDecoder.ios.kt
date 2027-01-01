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
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFRetain
import platform.CoreFoundation.kCFBooleanTrue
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

/**
 * ImageIO unpacks a JPEG small from the start, and any other picture whole first: 32 bytes can name one of a gigabyte.
 * 64 million pixels take 256 MB. Every photo of a phone and a picture of a very long page have fewer.
 */
private const val MOST_PIXELS = 64_000_000L
private const val MOST_JPEG_PIXELS = 4 * MOST_PIXELS

internal actual fun pictureSize(head: ByteArray): IntSize? = head.asPicture(read = ::statedSize) ?: head.asPicture(whole = false, ::statedSize)

private fun statedSize(source: CGImageSourceRef): IntSize? {
    val says = CGImageSourceCopyPropertiesAtIndex(source, 0u, null)?.let { CFBridgingRelease(it) as? Map<*, *> } ?: return null
    fun number(name: String) = (says[name] as? NSNumber)?.intValue ?: 0
    val width = number("PixelWidth")
    val height = number("PixelHeight")
    return when {
        width <= 0 || height <= 0 -> null
        // A camera held upright writes a picture that lies on its side and says so.
        number("Orientation") >= 5 -> IntSize(height, width)
        else -> IntSize(width, height)
    }
}

/** ImageIO reads what the phone's own photos are in, HEIC too, and makes them small while it unpacks them. */
actual fun decodeSampledImage(bytes: ByteArray, maxPx: Int): ImageBitmap? = bytes.asPicture { source ->
    val size = statedSize(source) ?: return@asPicture null
    val isJpeg = CFBridgingRelease(CFRetain(CGImageSourceGetType(source))) == "public.jpeg"
    if (size.width.toLong() * size.height > if (isJpeg) MOST_JPEG_PIXELS else MOST_PIXELS) return@asPicture null
    val options = CFDictionaryCreateMutable(null, 3, kCFTypeDictionaryKeyCallBacks.ptr, kCFTypeDictionaryValueCallBacks.ptr)
    val longEdge = CFBridgingRetain(NSNumber(int = maxPx))
    CFDictionaryAddValue(options, kCGImageSourceCreateThumbnailFromImageAlways, kCFBooleanTrue)
    CFDictionaryAddValue(options, kCGImageSourceCreateThumbnailWithTransform, kCFBooleanTrue)
    CFDictionaryAddValue(options, kCGImageSourceThumbnailMaxPixelSize, longEdge)
    val image = CGImageSourceCreateThumbnailAtIndex(source, 0u, options)
    CFRelease(longEdge)
    CFRelease(options)
    image?.let { drawn -> bitmapOf(drawn).also { CGImageRelease(drawn) } }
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
