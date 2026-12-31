package dev.usetroupe.android.feature.hosts

import kotlinx.cinterop.addressOf
import kotlinx.cinterop.useContents
import kotlinx.cinterop.usePinned
import platform.CoreGraphics.CGBitmapContextCreate
import platform.CoreGraphics.CGColorSpaceCreateDeviceGray
import platform.CoreGraphics.CGColorSpaceRelease
import platform.CoreGraphics.CGContextDrawImage
import platform.CoreGraphics.CGContextRelease
import platform.CoreGraphics.CGImageAlphaInfo
import platform.CoreGraphics.CGImageRelease
import platform.CoreGraphics.CGRectMake
import platform.CoreImage.CIContext
import platform.CoreImage.CIFilter
import platform.CoreImage.createCGImage
import platform.CoreImage.filterWithName
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.dataUsingEncoding
import platform.Foundation.setValue

/** The phone's own generator draws one pixel for a square, with a light edge round the code that [QrImage] has already. */
internal actual fun qrCode(text: String): QrCode {
    val filter = checkNotNull(CIFilter.filterWithName("CIQRCodeGenerator"))
    @Suppress("CAST_NEVER_SUCCEEDS")
    filter.setValue((text as NSString).dataUsingEncoding(NSUTF8StringEncoding), forKey = "inputMessage")
    filter.setValue("L", forKey = "inputCorrectionLevel")
    val drawn = checkNotNull(filter.outputImage) { "The text is too long for a QR code" }
    val side = drawn.extent.useContents { size.width.toInt() }
    val grey = ByteArray(side * side)
    val image = CIContext().createCGImage(drawn, fromRect = drawn.extent)
    val space = CGColorSpaceCreateDeviceGray()
    grey.usePinned {
        val page = CGBitmapContextCreate(it.addressOf(0), side.toULong(), side.toULong(), 8u, side.toULong(), space, CGImageAlphaInfo.kCGImageAlphaNone.value)
        CGContextDrawImage(page, CGRectMake(0.0, 0.0, side.toDouble(), side.toDouble()), image)
        CGContextRelease(page)
    }
    CGColorSpaceRelease(space)
    CGImageRelease(image)
    // The square in the top left corner is always dark, so the edge ends there.
    val edge = grey.indexOfFirst { it >= 0 && it < 64 } / side
    return QrCode(side - 2 * edge) { x, y -> grey[(y + edge) * side + x + edge] in 0..63 }
}
