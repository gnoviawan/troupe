package dev.usetroupe.android.ui

import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import dev.usetroupe.android.core.data.workspace.LinkPreviewApi
import dev.usetroupe.android.core.data.workspace.LinkPreviewData
import dev.usetroupe.android.feature.chat.transcript.markdown.LinkPreview
import dev.usetroupe.android.feature.chat.transcript.markdown.LinkPreviews
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap

/**
 * The transcript's link cards over the shown host's `POST /link/preview`, one request per URL per
 * app session however many cards show it (`loadLinkPreview`, `src/renderer/lib/link-preview-api.ts`).
 * A settled miss is cached too, so a URL with no title is asked once. [api] reads the current
 * host each time, so a host switch asks the new host.
 */
class HostLinkPreviews(private val api: () -> LinkPreviewApi?) : LinkPreviews {
    private val settled = ConcurrentHashMap<String, Answer>()
    private val inflight = ConcurrentHashMap<String, CompletableDeferred<LinkPreview?>>()

    /** A cached answer; [preview] null is a settled "show the plain link". */
    private class Answer(val preview: LinkPreview?)

    override fun peek(url: String): LinkPreview? = settled[url]?.preview

    override suspend fun load(url: String): LinkPreview? {
        settled[url]?.let { return it.preview }
        val mine = CompletableDeferred<LinkPreview?>()
        val running = inflight.putIfAbsent(url, mine)
        if (running != null) return running.await()
        val preview = runCatching { api()?.resolve(url)?.let { withContext(Dispatchers.Default) { it.toPreview() } } }.getOrNull()
        if (settled.size >= MAX_ENTRIES) settled.keys.firstOrNull()?.let(settled::remove)
        settled[url] = Answer(preview)
        inflight.remove(url)
        mine.complete(preview)
        return preview
    }

    private fun LinkPreviewData.toPreview(): LinkPreview = LinkPreview(url, title, siteName, iconDataUri?.let(::decodeIcon))

    private companion object {
        const val MAX_ENTRIES = 300

        /** A `data:<mime>;base64,` favicon as a bitmap; SVG and anything undecodable is null (the globe shows). */
        fun decodeIcon(uri: String): ImageBitmap? {
            if (!uri.startsWith("data:")) return null
            val comma = uri.indexOf(',')
            if (comma < 0 || !uri.substring(0, comma).endsWith(";base64")) return null
            val bytes = runCatching { Base64.decode(uri.substring(comma + 1), Base64.DEFAULT) }.getOrNull() ?: return null
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
        }
    }
}
