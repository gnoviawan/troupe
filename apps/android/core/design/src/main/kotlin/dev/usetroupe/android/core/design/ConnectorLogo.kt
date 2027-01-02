package dev.usetroupe.android.core.design

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** A logo on its way; [image] is null when it cannot be drawn. */
private class DrawnLogo(val image: ImageBitmap?)

/** The logo of a connector from its `data:` address [logo]; a plug without one and for one
 * that does not show on its tile. Its place stays empty while it is drawn. */
@Composable
fun ConnectorLogo(logo: String?, size: Dp, modifier: Modifier = Modifier, tint: Color = TroupeTheme.colors.secondaryForeground) {
    val px = with(LocalDensity.current) { size.roundToPx() }
    val ink = tint.copy(alpha = 1f)
    val tile = TroupeTheme.colors.muted.compositeOver(TroupeTheme.colors.background)
    val drawn by produceState<DrawnLogo?>(null, logo, px, ink, tile) { value = DrawnLogo(logo?.let { draw(it, px, ink) }?.takeIf { it.isSeenOn(tile) }) }
    val image = drawn?.image
    when {
        image != null -> Image(image, contentDescription = null, modifier = modifier.size(size), alpha = tint.alpha)
        logo != null && drawn == null -> Spacer(modifier.size(size))
        else -> Icon(TroupeIcons.Plug, contentDescription = null, tint = tint, modifier = modifier.size(size))
    }
}

private suspend fun draw(logo: String, px: Int, ink: Color): ImageBitmap? {
    val data = parseDataUrl(logo) ?: return null
    if (!data.mime.startsWith("image/")) return null
    return withContext(Dispatchers.Default) {
        data.bytes()?.let { if (data.mime == "image/svg+xml") drawSvg(it.decodeToString(), px, ink) else decodeSampledImage(it, px) }
    }
}
