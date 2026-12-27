package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import dev.usetroupe.android.core.design.TroupeColors

/*
 * The colours, corners and lengths a program writes, checked before use. A colour is one of the
 * list's names, drawn in the theme's own colour for it, or a CSS colour.
 */

/** The colours of a chart's series, in the order that keeps neighbours furthest apart for colour-blind readers. */
internal fun seriesColors(colors: TroupeColors): List<Color> =
    with(colors) { listOf(projectBlue, projectOrange, projectPurple, projectGreen, projectPink, projectCyan) }

/** [name] as a glyph, a stroke or, once it is [readableOn] what is behind it, as text. */
internal fun cardColor(colors: TroupeColors, name: String): Color? = when (name) {
    "" -> null
    "ink", "surface" -> colors.foreground
    "muted", "faint" -> colors.mutedForeground
    "canvas" -> colors.card
    "border" -> colors.border
    "info" -> colors.projectBlue
    "success" -> colors.success
    "warning" -> colors.warning
    "danger" -> colors.destructive
    "purple" -> colors.projectPurple
    "pink" -> colors.projectPink
    "chart1", "chart2", "chart3", "chart4", "chart5", "chart6" -> seriesColors(colors)[name.last() - '1']
    else -> cssColor(name)
}

/** The fill of a box of the colour [name]. */
internal fun cardFill(colors: TroupeColors, name: String): Color? = when (name) {
    "canvas" -> colors.card
    "surface" -> colors.muted.copy(alpha = 0.4f)
    "surface-strong" -> colors.muted
    "info", "success", "warning", "danger", "purple", "pink" -> cardColor(colors, name)?.copy(alpha = 0.1f)
    else -> cardColor(colors, name)
}

/** The text colours on a box filled with [fill], as they are around it unless they would not read there. */
internal fun CardInk.on(fill: Color): CardInk {
    val ground = Color(
        red = fill.red * fill.alpha + ground.red * (1 - fill.alpha),
        green = fill.green * fill.alpha + ground.green * (1 - fill.alpha),
        blue = fill.blue * fill.alpha + ground.blue * (1 - fill.alpha),
    )
    if (contrast(fore, ground) >= READS && contrast(quiet, ground) >= READS_LARGE) return copy(ground = ground)
    val ink = if (contrast(Color.Black, ground) > contrast(Color.White, ground)) Color.Black else Color.White
    return CardInk(ink, ink, ground)
}

private const val READS = 4.5f
private const val READS_LARGE = 3f

internal fun contrast(a: Color, b: Color): Float {
    val (x, y) = a.luminance() + 0.05f to b.luminance() + 0.05f
    return maxOf(x, y) / minOf(x, y)
}

/** This colour as text on [ground]: it moves toward white or black until it reads. */
internal fun Color.readableOn(ground: Color): Color {
    val toward = if (ground.luminance() < 0.18f) Color.White else Color.Black
    for (step in 0..20) lerp(this, toward, step / 20f).let { if (contrast(it, ground) >= READS) return it }
    return toward
}

/** A corner radius: a size's name, or dp. */
internal fun CardElement.radius(): Dp? = when (val value = this["radius"]) {
    is CardValue.Num -> value.value.takeIf(Double::isFinite)?.coerceIn(0.0, 999.0)?.dp
    is CardValue.Text -> when (value.value) {
        "sm" -> 6.dp
        "md" -> 10.dp
        "lg" -> 12.dp
        "xl" -> 14.dp
        "full" -> 999.dp
        else -> null
    }
    else -> null
}

/** A width or a height: dp, or a share of the room there is. */
internal sealed interface CardLength {
    data class Fixed(val size: Dp) : CardLength

    data class Share(val part: Float) : CardLength
}

private const val LONGEST_SIDE = 2000.0
private val Length = Regex("""([0-9.]+)\s*(px|em|rem|%|)""")

internal fun CardElement.length(prop: String): CardLength? {
    number(prop)?.let { return CardLength.Fixed(it.coerceIn(0.0, LONGEST_SIDE).dp) }
    val (digits, unit) = Length.matchEntire(text(prop).trim())?.destructured ?: return null
    val size = digits.toDoubleOrNull() ?: return null
    return when (unit) {
        "%" -> CardLength.Share((size / 100).coerceIn(0.0, 1.0).toFloat())
        "em", "rem" -> CardLength.Fixed((size * 16).coerceAtMost(LONGEST_SIDE).dp)
        else -> CardLength.Fixed(size.coerceAtMost(LONGEST_SIDE).dp)
    }
}

/** The size [element] asks for. A share of a height that follows its content is that content's height. */
internal fun Modifier.sized(element: CardElement): Modifier {
    val wide = when (val width = element.length("width")) {
        is CardLength.Fixed -> width(width.size)
        is CardLength.Share -> fillMaxWidth(width.part)
        null -> this
    }
    return (element.length("height") as? CardLength.Fixed)?.let { wide.height(it.size) } ?: wide
}

/** A CSS colour: hex, `rgb()`, `hsl()` or a name. */
internal fun cssColor(written: String): Color? {
    val css = written.trim().lowercase()
    CssNames[css]?.let { return it }
    if (css == "transparent") return Color.Transparent
    if (css.startsWith("#")) return hexColor(css.drop(1))
    val (kind, inside) = Call.matchEntire(css)?.destructured ?: return null
    val parts = inside.split(',', '/', ' ').filter(String::isNotBlank)
    if (parts.size !in 3..4) return null
    val alpha = parts.getOrNull(3)?.let { part(it, 1f) ?: return null } ?: 1f
    return if (kind == "rgb") {
        val (red, green, blue) = parts.take(3).map { part(it, 255f) ?: return null }
        Color(red, green, blue, alpha)
    } else {
        val hue = parts[0].removeSuffix("deg").toFloatOrNull()?.takeIf(Float::isFinite) ?: return null
        val (saturation, lightness) = parts.subList(1, 3).map { part(it, 100f) ?: return null }
        Color.hsl(((hue % 360) + 360) % 360, saturation, lightness, alpha)
    }
}

private val Call = Regex("""(rgb|hsl)a?\((.*)\)""")

/** `50%` or `128` of [whole], from 0 to 1. */
private fun part(written: String, whole: Float): Float? {
    val size = written.removeSuffix("%").toFloatOrNull()?.takeIf(Float::isFinite) ?: return null
    return (size / if (written.endsWith("%")) 100f else whole).coerceIn(0f, 1f)
}

private fun hexColor(digits: String): Color? {
    val full = if (digits.length in 3..4) digits.map { "$it$it" }.joinToString("") else digits
    if (full.length != 6 && full.length != 8) return null
    val value = full.padEnd(8, 'f').toLongOrNull(16) ?: return null
    return Color(((value and 0xff) shl 24) or (value shr 8))
}

private val CssNames: Map<String, Color> by lazy {
    NAMED.split(' ').chunked(2).associate { (name, hex) -> name to hexColor(hex)!! }
}

private const val NAMED =
    "aliceblue f0f8ff antiquewhite faebd7 aqua 00ffff aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 black 000000 " +
    "blanchedalmond ffebcd blue 0000ff blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 " +
    "chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c cyan 00ffff darkblue 00008b darkcyan " +
    "008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgreen 006400 darkgrey a9a9a9 darkkhaki bdb76b darkmagenta 8b008b " +
    "darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f " +
    "darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 " +
    "deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen " +
    "228b22 fuchsia ff00ff gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 goldenrod daa520 gray 808080 green 008000 " +
    "greenyellow adff2f grey 808080 honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c " +
    "lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan " +
    "e0ffff lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgreen 90ee90 lightgrey d3d3d3 lightpink ffb6c1 lightsalmon " +
    "ffa07a lightseagreen 20b2aa lightskyblue 87cefa lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de " +
    "lightyellow ffffe0 lime 00ff00 limegreen 32cd32 linen faf0e6 magenta ff00ff maroon 800000 mediumaquamarine 66cdaa " +
    "mediumblue 0000cd mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen " +
    "00fa9a mediumturquoise 48d1cc mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin " +
    "ffe4b5 navajowhite ffdead navy 000080 oldlace fdf5e6 olive 808000 olivedrab 6b8e23 orange ffa500 orangered ff4500 orchid " +
    "da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff " +
    "ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 purple 800080 red ff0000 rosybrown bc8f8f royalblue 4169e1 " +
    "saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee sienna a0522d silver c0c0c0 skyblue " +
    "87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c " +
    "teal 008080 thistle d8bfd8 tomato ff6347 transparent 000000 turquoise 40e0d0 violet ee82ee wheat f5deb3 white ffffff " +
    "whitesmoke f5f5f5 yellow ffff00 yellowgreen 9acd32"
