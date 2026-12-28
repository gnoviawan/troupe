package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.ui.graphics.ImageBitmap
import dev.usetroupe.android.core.design.decodeSampledImage
import dev.usetroupe.android.core.design.parseDataUrl

/** Decodes `data:` pictures where it is called, so a capture never holds one still loading. */
internal object InstantMediaLoader : MediaLoader {
    override suspend fun image(url: String, maxPx: Int): ImageBitmap? = parseDataUrl(url)?.bytes()?.let { decodeSampledImage(it, maxPx) }

    override suspend fun videoInfo(url: String): VideoInfo? = null
}
