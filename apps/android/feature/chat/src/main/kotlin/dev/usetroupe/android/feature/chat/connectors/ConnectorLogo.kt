package dev.usetroupe.android.feature.chat.connectors

import androidx.compose.foundation.Image
import androidx.compose.material3.Icon
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.drawSvg
import dev.usetroupe.android.feature.chat.transcript.media.DataUrlMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.parseDataUrl
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The logo of a connector from its `data:` address [logo]; a plug without one, and until it is drawn. */
@Composable
fun ConnectorLogo(logo: String?, size: Dp, modifier: Modifier = Modifier, tint: Color = TroupeTheme.colors.secondaryForeground) {
    val px = with(LocalDensity.current) { size.roundToPx() }
    val ink = tint.copy(alpha = 1f)
    val image by produceState<ImageBitmap?>(null, logo, px, ink) { value = logo?.let { draw(it, px, ink) } }
    val drawn = image
    if (drawn == null) {
        Icon(TroupeIcons.Plug, contentDescription = null, tint = tint, modifier = modifier.size(size))
    } else {
        Image(drawn, contentDescription = null, modifier = modifier.size(size), alpha = tint.alpha)
    }
}

private suspend fun draw(logo: String, px: Int, ink: Color): ImageBitmap? {
    val data = parseDataUrl(logo) ?: return null
    if (data.mime != "image/svg+xml") return DataUrlMediaLoader.image(logo, px)
    return withContext(Dispatchers.Default) { data.bytes()?.let { drawSvg(it.decodeToString(), px, ink) } }
}
