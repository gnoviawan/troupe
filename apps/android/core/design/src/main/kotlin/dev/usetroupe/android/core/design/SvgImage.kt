package dev.usetroupe.android.core.design

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.caverock.androidsvg.RenderOptions
import com.caverock.androidsvg.SVG

/**
 * An untrusted SVG drawn into a square of [px], its `currentColor` in [tint]. Null when it carries
 * anything but shapes ([sanitizeAgentSvg]) or cannot be drawn.
 */
fun drawSvg(svg: String, px: Int, tint: Color): ImageBitmap? {
    val safe = sanitizeAgentSvg(svg) ?: return null
    return runCatching {
        val image = SVG.getFromString(safe.replace(Regex(CURRENT_COLOR, RegexOption.IGNORE_CASE), hex(tint))).scalable()
        val bitmap = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
        image.renderToCanvas(Canvas(bitmap), RenderOptions().viewPort(0f, 0f, px.toFloat(), px.toFloat()))
        bitmap.asImageBitmap()
    }.getOrNull()
}
