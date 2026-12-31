package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.design.PictureFile
import kotlin.math.max
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.usePinned
import platform.Foundation.NSData
import platform.Foundation.NSFileCoordinator
import platform.Foundation.NSFileHandle
import platform.Foundation.NSNumber
import platform.Foundation.NSURL
import platform.Foundation.NSURLContentTypeKey
import platform.Foundation.NSURLFileSizeKey
import platform.Foundation.closeFile
import platform.Foundation.fileHandleForReadingFromURL
import platform.UniformTypeIdentifiers.UTType
import platform.UniformTypeIdentifiers.UTTypeImage
import platform.UniformTypeIdentifiers.conformsToType
import platform.posix.memcpy

/** What a file is when the phone's word for it is of no use here: the [AttachmentReader] then goes by its name. */
private const val SOME_BYTES = "application/octet-stream"

/**
 * A picked file as the [AttachmentReader] reads it. Its name, size and kind are there at once; a file in a cloud
 * comes to the phone when it is opened, so one that is refused for those is never fetched.
 */
internal class PickedUrl(private val url: NSURL, name: String? = null) : PickedFile {
    private val says: Map<Any?, *> = url.resourceValuesForKeys(listOf(NSURLContentTypeKey, NSURLFileSizeKey), error = null).orEmpty()

    override val name: String? = name ?: url.lastPathComponent
    override val size: Long? = (says[NSURLFileSizeKey] as? NSNumber)?.longLongValue

    /** Only the kinds it can tell better than the name: to iOS a `.ts` file is a video. */
    override val mime: String = (says[NSURLContentTypeKey] as? UTType).let { type ->
        val own = type?.preferredMIMEType
        when {
            type?.conformsToType(UTTypeImage) == true -> own ?: "image/x-unknown"
            own?.startsWith("text/") == true -> own
            else -> SOME_BYTES
        }
    }

    override fun start(limit: Long): ByteArray? = open { at ->
        val file = NSFileHandle.fileHandleForReadingFromURL(at, error = null) ?: return@open null
        try {
            file.readDataUpToLength(limit.toULong(), error = null)?.toByteArray()
        } finally {
            file.closeFile()
        }
    }

    override fun picture(jpeg: Boolean): PickedPicture? = open(PictureFile::at)?.let { file ->
        object : PickedPicture {
            override val longEdge = max(file.size.width, file.size.height)
            override val plain = file.plain

            override fun jpeg(maxEdge: Int, quality: Int): ByteArray? = file.jpeg(maxEdge, quality)
        }
    }

    /** Blocks until the file is on the phone. Where iOS has nobody to ask for that, the file is there or it is not. */
    private fun <T> open(read: (NSURL) -> T?): T? {
        var asked = false
        var got: T? = null
        NSFileCoordinator().coordinateReadingItemAtURL(url, options = 0u, error = null) { at ->
            asked = true
            got = at?.let(read)
        }
        return if (asked) got else read(url)
    }
}

private fun NSData.toByteArray(): ByteArray {
    val bytes = ByteArray(length.toInt())
    if (bytes.isNotEmpty()) bytes.usePinned { memcpy(it.addressOf(0), this.bytes, length) }
    return bytes
}
