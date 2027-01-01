package dev.usetroupe.android.core.design

import androidx.compose.ui.unit.IntSize
import kotlinx.cinterop.readBytes
import kotlinx.cinterop.reinterpret
import platform.CoreFoundation.CFDataCreateMutable
import platform.CoreFoundation.CFDataGetBytePtr
import platform.CoreFoundation.CFDataGetLength
import platform.CoreFoundation.CFRelease
import platform.CoreFoundation.CFRetain
import platform.CoreGraphics.CGImageRef
import platform.CoreGraphics.CGImageRelease
import platform.Foundation.CFBridgingRelease
import platform.Foundation.CFBridgingRetain
import platform.Foundation.NSNumber
import platform.Foundation.NSURL
import platform.ImageIO.CGImageDestinationAddImage
import platform.ImageIO.CGImageDestinationCreateWithData
import platform.ImageIO.CGImageDestinationFinalize
import platform.ImageIO.CGImageSourceCreateWithURL
import platform.ImageIO.CGImageSourceGetType
import platform.ImageIO.CGImageSourceRef
import platform.ImageIO.kCGImageDestinationLossyCompressionQuality

/**
 * What a picture may take unpacked, since most formats cannot be made small on the way: 100 megapixels, or 50 of
 * 16 bits. The longest panorama and the finest photo of an iPhone take 250 MB.
 */
private const val MOST_BYTES = 400_000_000L

/**
 * A picture in a file, in any format the phone reads, HEIC too. ImageIO takes of the file what it needs and
 * makes the picture small while it unpacks it.
 */
class PictureFile private constructor(private val url: NSURL, says: PictureWords, type: String?) {
    /** What it is by its bytes, whatever its name or the phone says of the file. */
    val mime: String = MIMES[type] ?: "image/x-unknown"

    /** As it stands upright. */
    val size: IntSize = says.size

    /** It stands upright and does not say where it was taken. */
    val plain: Boolean = says.orientation <= 1 && !says.hasPlace

    /** It again as a JPEG: upright, at most [maxEdge] on its long edge, and without what the camera wrote about it. */
    fun jpeg(maxEdge: Int, quality: Int): ByteArray? = url.asPicture { source ->
        source.smallImage(maxEdge)?.let { image -> image.toJpeg(quality).also { CGImageRelease(image) } }
    }

    companion object {
        /** Null when the phone knows no picture in it, or one too large to unpack. */
        fun at(url: NSURL): PictureFile? = url.asPicture { source ->
            pictureWords(source)?.takeIf { it.fits }?.let { PictureFile(url, it, CFBridgingRelease(CFRetain(CGImageSourceGetType(source))) as? String) }
        }

        /** Those an agent reads as they are. */
        private val MIMES = mapOf("public.png" to "image/png", "public.jpeg" to "image/jpeg", "com.compuserve.gif" to "image/gif", "org.webmproject.webp" to "image/webp")
    }
}

internal fun <T> NSURL.asPicture(read: (CGImageSourceRef) -> T?): T? {
    val address = CFBridgingRetain(this)
    val source: CGImageSourceRef? = CGImageSourceCreateWithURL(address?.reinterpret(), null)
    CFRelease(address)
    source ?: return null
    return try {
        read(source)
    } finally {
        CFRelease(source)
    }
}

private fun CGImageRef.toJpeg(quality: Int): ByteArray? {
    val file = CFDataCreateMutable(null, 0)
    val type = CFBridgingRetain("public.jpeg")
    val writer = CGImageDestinationCreateWithData(file, type?.reinterpret(), 1u, null)
    CFRelease(type)
    val written = writer != null && withOptions(kCGImageDestinationLossyCompressionQuality to NSNumber(double = quality / 100.0)) { options ->
        CGImageDestinationAddImage(writer, this, options)
        CGImageDestinationFinalize(writer)
    }
    writer?.let(::CFRelease)
    val bytes = if (written) CFDataGetBytePtr(file)?.readBytes(CFDataGetLength(file).toInt()) else null
    CFRelease(file)
    return bytes
}

internal val PictureWords.fits: Boolean get() = size.width.toLong() * size.height * (if (depth > 8) 8 else 4) <= MOST_BYTES
