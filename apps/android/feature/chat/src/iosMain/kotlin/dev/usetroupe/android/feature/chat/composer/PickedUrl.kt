package dev.usetroupe.android.feature.chat.composer

import dev.usetroupe.android.core.data.composer.guessMimeType
import dev.usetroupe.android.core.data.composer.isImageMime
import dev.usetroupe.android.core.data.composer.isTextLike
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
import platform.darwin.DISPATCH_QUEUE_PRIORITY_DEFAULT
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.dispatch_after
import platform.darwin.dispatch_get_global_queue
import platform.darwin.dispatch_time
import platform.posix.memcpy

/** What a file is when the phone's word for it is of no use here: the [AttachmentReader] then goes by its name. */
private const val SOME_BYTES = "application/octet-stream"

/**
 * A picked file as the [AttachmentReader] reads it. Its name, its size and what iOS takes it for are there at once; a
 * file in a cloud comes to the phone when it is opened, so one that is refused for those is never fetched.
 */
internal class PickedUrl(private val url: NSURL, name: String? = null, private val fetch: FileFetch = Coordinated) : PickedFile {
    override val name: String? = name ?: url.lastPathComponent
    override val size: Long? = (says(NSURLFileSizeKey) as? NSNumber)?.longLongValue

    private val type = says(NSURLContentTypeKey) as? UTType
    private val picture: PictureFile? by lazy { open(PictureFile::at) }

    /**
     * What is code or text by its name is that: to iOS a `.ts` file is a video. What iOS knows as another kind is not
     * fetched for a look. Of the rest the bytes say whether it is a picture, since iOS does not name every file's type.
     */
    override val mime: String by lazy {
        val named = type?.preferredMIMEType
        val image = type?.conformsToType(UTTypeImage) == true
        when {
            isTextLike(this.name.orEmpty(), null) -> SOME_BYTES
            named?.startsWith("text/") == true -> named
            named != null && named != SOME_BYTES && !image -> SOME_BYTES
            else -> picture?.mime ?: if (image || isImageMime(guessMimeType(this.name.orEmpty()))) "image/x-unknown" else SOME_BYTES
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

    override fun picture(jpeg: Boolean): PickedPicture? = picture?.let { file ->
        object : PickedPicture {
            override val longEdge = max(file.size.width, file.size.height)
            override val plain = file.plain

            override fun jpeg(maxEdge: Int, quality: Int): ByteArray? = file.jpeg(maxEdge, quality)
        }
    }

    /** One at a time, since iOS says nothing at all when it cannot say one of them. */
    private fun says(key: String?): Any? = url.resourceValuesForKeys(listOf(key), error = null)?.get(key)

    private fun <T> open(read: (NSURL) -> T?): T? {
        var got: T? = null
        fetch.open(url) { got = read(it) }
        return got
    }
}

internal fun interface FileFetch {
    /** Lends [use] the file at [url] once it is on the phone, and blocks until then. It is not called for one that does not come. */
    fun open(url: NSURL, use: (NSURL) -> Unit)
}

/** iOS fetches a file from its cloud for this, which may take a while or never end. */
private object Coordinated : FileFetch {
    override fun open(url: NSURL, use: (NSURL) -> Unit) {
        val coordinator = NSFileCoordinator()
        var there = false
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, FETCH_NANOS), dispatch_get_global_queue(DISPATCH_QUEUE_PRIORITY_DEFAULT.toLong(), 0u)) { if (!there) coordinator.cancel() }
        coordinator.coordinateReadingItemAtURL(url, options = 0u, error = null) { at ->
            there = true
            at?.let(use)
        }
    }
}

private const val FETCH_NANOS = 60_000_000_000L

private fun NSData.toByteArray(): ByteArray {
    val bytes = ByteArray(length.toInt())
    if (bytes.isNotEmpty()) bytes.usePinned { memcpy(it.addressOf(0), this.bytes, length) }
    return bytes
}
