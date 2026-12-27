package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.draw.innerShadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.shadow.Shadow
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp

/** One CSS `box-shadow` layer: `[inset] x y blur spread color`. */
@Immutable
data class ShadowLayer(
    val x: Dp,
    val y: Dp,
    val blur: Dp,
    val spread: Dp,
    val color: Color,
    val inset: Boolean = false,
)

/**
 * A CSS `box-shadow` stack, first layer on top (CSS order). Build it from the
 * PWA's own strings with [parse], so the values stay copy-paste exact.
 */
@Immutable
data class TroupeShadow(val layers: List<ShadowLayer>) {
    companion object {
        val None = TroupeShadow(emptyList())

        /**
         * Parses `0 0 0 0.5px #000000, 0 1px 3px #000000b3, inset 0 1px 0 #ffffff66`.
         * Colours: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(r g b / a)` and `oklch(l 0 0 / a)`
         * (achromatic only, which is all the theme's shadows use).
         */
        fun parse(css: String): TroupeShadow {
            if (css.isBlank() || css.trim() == "none") return None
            return TroupeShadow(splitTopLevel(css).map(::parseLayer).filter { it.color.alpha > 0f })
        }

        private fun splitTopLevel(css: String): List<String> {
            val out = mutableListOf<String>()
            var depth = 0
            var start = 0
            css.forEachIndexed { i, c ->
                when (c) {
                    '(' -> depth++
                    ')' -> depth--
                    ',' -> if (depth == 0) {
                        out += css.substring(start, i).trim()
                        start = i + 1
                    }
                }
            }
            out += css.substring(start).trim()
            return out
        }

        private fun parseLayer(layer: String): ShadowLayer {
            val inset = layer.startsWith("inset ")
            val body = layer.removePrefix("inset ").trim()
            val colorStart = listOf(body.indexOf('#'), body.indexOf("rgb("), body.indexOf("oklch("))
                .filter { it > 0 }
                .minOrNull()
            require(colorStart != null) { "no colour in shadow layer '$layer'" }
            val lengths = body.substring(0, colorStart).trim().split(Regex("\\s+")).map(::length)
            require(lengths.size in 2..4) { "bad lengths in shadow layer '$layer'" }
            return ShadowLayer(
                x = lengths[0],
                y = lengths[1],
                blur = lengths.getOrElse(2) { 0.dp },
                spread = lengths.getOrElse(3) { 0.dp },
                color = cssColor(body.substring(colorStart).trim()),
                inset = inset,
            )
        }

        private fun length(token: String): Dp = token.removeSuffix("px").toFloat().dp

        internal fun cssColor(value: String): Color {
            if (value.startsWith("#")) {
                val hex = value.drop(1)
                val full = when (hex.length) {
                    3, 4 -> hex.map { "$it$it" }.joinToString("")
                    else -> hex
                }
                val rgb = full.substring(0, 6).toLong(16)
                val alpha = if (full.length == 8) full.substring(6, 8).toInt(16) else 0xFF
                return Color((alpha.toLong() shl 24) or rgb)
            }
            val fn = Regex("^(rgb|oklch)\\((.*)\\)$").matchEntire(value)
                ?: error("unsupported shadow colour '$value'")
            val (name, args) = fn.destructured
            val parts = args.split("/").map { it.trim() }
            val alpha = parts.getOrNull(1)?.toFloat() ?: 1f
            val channels = parts[0].split(Regex("\\s+")).map { it.toFloat() }
            return when (name) {
                "rgb" -> Color(channels[0] / 255f, channels[1] / 255f, channels[2] / 255f, alpha)
                else -> {
                    require(channels[1] == 0f) { "only achromatic oklch() shadows are supported" }
                    // Achromatic OKLCH: linear luminance is L^3.
                    val v = srgbFromLinear(channels[0] * channels[0] * channels[0])
                    Color(v, v, v, alpha)
                }
            }
        }

        private fun srgbFromLinear(c: Float): Float =
            if (c <= 0.0031308f) 12.92f * c else (1.055f * Math.pow(c.toDouble(), 1 / 2.4) - 0.055).toFloat()
    }
}

/** `#rrggbbaa` for interpolating a theme colour into a CSS shadow string. */
internal fun Color.cssHex(): String {
    val argb = toArgb().toLong() and 0xFFFFFFFFL
    val rgba = ((argb and 0xFFFFFFL) shl 8) or (argb ushr 24)
    return "#" + rgba.toString(16).padStart(8, '0')
}

/**
 * Draws [shadow] the way CSS does: drop layers beneath, the [fill] behind the
 * content, inset layers above the fill. Pass the element's fill here (instead
 * of a separate `background`) so inset bevels land on top of it.
 */
fun Modifier.troupeShadow(
    shadow: TroupeShadow,
    shape: Shape,
    fill: Color = Color.Transparent,
): Modifier {
    var m = this
    // CSS paints the first layer on top; a modifier chain paints the first one first (beneath).
    for (layer in shadow.layers.asReversed()) {
        if (layer.inset) continue
        m = m.dropShadow(shape, layer.toShadow())
    }
    if (fill.alpha > 0f) m = m.background(fill, shape)
    for (layer in shadow.layers.asReversed()) {
        if (!layer.inset) continue
        m = m.innerShadow(shape, layer.toShadow())
    }
    return m
}

private fun ShadowLayer.toShadow(): Shadow =
    Shadow(radius = blur, color = color, spread = spread, offset = DpOffset(x, y))

/**
 * The shadow tokens of one appearance (`tailwind.config.ts:178-205`, values from
 * `lib/themes/component-tokens.ts`, `termul-brand.ts` and `termul-light-chrome.ts`).
 */
@Immutable
data class TroupeShadows(
    val xs: TroupeShadow,
    val sm: TroupeShadow,
    val md: TroupeShadow,
    val lg: TroupeShadow,
    val xl: TroupeShadow,
    val pill: TroupeShadow,
    val panel: TroupeShadow,
    val menu: TroupeShadow,
    val composer: TroupeShadow,
    /** The one raised thing of a phone page: the composer dock or a card. */
    val dock: TroupeShadow,
    val promptPanel: TroupeShadow,
    /** Secondary buttons, grouped sheet cards, the grab handle. */
    val control: TroupeShadow,
    /** Primary / composer fill. */
    val emboss: TroupeShadow,
    val embossHover: TroupeShadow,
    /** `.keycap`, the neutral "you are here" selection. */
    val keycap: TroupeShadow,
    val rail: TroupeShadow,
    /** `MobileSheet` drop, `0 -4px 16px #00000066` (`ui/mobile-sheet.tsx:259`). */
    val mobileSheet: TroupeShadow,
) {
    companion object {
        private const val MOBILE_SHEET = "0 -4px 16px #00000066"

        fun dark(colors: TroupeColors = TroupeColors.Dark): TroupeShadows {
            val panel = TroupeShadow.parse("0 12px 32px oklch(0 0 0 / 0.45)")
            return TroupeShadows(
                xs = TroupeShadow.parse("0 1px 2px 0 rgb(0 0 0 / 0.05)"),
                sm = TroupeShadow.parse("0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)"),
                md = TroupeShadow.parse("0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)"),
                lg = TroupeShadow.parse("0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)"),
                xl = TroupeShadow.parse("0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)"),
                pill = TroupeShadow.parse("0 4px 16px oklch(0 0 0 / 0.4)"),
                panel = panel,
                menu = TroupeShadow.parse("0 12px 32px oklch(0 0 0 / 0.6)"),
                composer = TroupeShadow.None,
                dock = TroupeShadow.parse("0 0 0 0.5px ${colors.popoverEdge.cssHex()}, 0 8px 24px -6px #000000b3"),
                promptPanel = panel,
                control = TroupeShadow.parse(
                    "0 0 0 0.5px ${colors.popoverEdge.cssHex()}, 0 1px 2px rgb(0 0 0 / 0.5)",
                ),
                emboss = TroupeShadow.parse(
                    "0 0 0 0.5px #000000, 0 1px 3px #000000b3, inset 0 0 0 0.5px #ffffff1f, " +
                        "inset 0 1px 0 #ffffff66, inset 0 -2px 0 #00000059",
                ),
                embossHover = TroupeShadow.parse(
                    "0 0 0 0.5px #000000, 0 2px 4px #000000cc, inset 0 0 0 0.5px #ffffff29, " +
                        "inset 0 1px 0 #ffffff80, inset 0 -2px 0 #00000066",
                ),
                keycap = TroupeShadow.parse(
                    "inset 0 1px 0 ${colors.ring.copy(alpha = 0.08f).cssHex()}, 0 1px 2px #00000040",
                ),
                rail = TroupeShadow.parse("0 0 0 0.5px ${colors.railEdge.cssHex()}, 0 1px 2px rgb(0 0 0 / 0.5)"),
                mobileSheet = TroupeShadow.parse(MOBILE_SHEET),
            )
        }

        fun light(): TroupeShadows {
            val ink = "#171717"
            val control = "0 0 0 1px ${ink}14, 0 1px 2px ${ink}1f"
            val card = "0 0 0 1px ${ink}12, 0 1px 2px ${ink}1a, 0 3px 4px -2px ${ink}0f"
            val default = "0 0 0 0.5px ${ink}0f, 0 1px 1px -1px ${ink}1a, 0 1px 2px 0 ${ink}0d"
            val large = "0 0 0 0.5px ${ink}0f, 0 2px 3px -2px ${ink}0f, 0 3px 12px -4px ${ink}1a, 0 4px 16px -8px ${ink}0d"
            val extraLarge = "0 0 0 0.5px ${ink}0f, 0 8px 40px 0 ${ink}0d, 0 12px 32px -16px ${ink}26"
            return TroupeShadows(
                xs = TroupeShadow.parse(default),
                sm = TroupeShadow.parse(default),
                md = TroupeShadow.parse(large),
                lg = TroupeShadow.parse(large),
                xl = TroupeShadow.parse(extraLarge),
                pill = TroupeShadow.parse(large),
                panel = TroupeShadow.parse(extraLarge),
                menu = TroupeShadow.parse(extraLarge),
                composer = TroupeShadow.parse(card),
                dock = TroupeShadow.parse("0 0 0 0.5px ${ink}24, 0 2px 6px -2px ${ink}14, 0 8px 24px -8px ${ink}1f"),
                promptPanel = TroupeShadow.parse(card),
                control = TroupeShadow.parse(control),
                emboss = TroupeShadow.parse(
                    "0 0 0 0.5px #17171733, 0 1px 2px #17171726, 0 2px 4px -1px #1717171a, " +
                        "inset 0 1px 0 #ffffff47, inset 0 -1px 0 #00000026",
                ),
                embossHover = TroupeShadow.parse(
                    "0 0 0 0.5px #1717173d, 0 1px 2px #1717172e, 0 3px 6px -1px #17171724, " +
                        "inset 0 1px 0 #ffffff52, inset 0 -1px 0 #0000002e",
                ),
                keycap = TroupeShadow.parse(control),
                rail = TroupeShadow.parse("$control, 0 4px 8px -4px ${ink}1a"),
                mobileSheet = TroupeShadow.parse(MOBILE_SHEET),
            )
        }

        val Dark: TroupeShadows = dark()
        val Light: TroupeShadows = light()
    }
}
