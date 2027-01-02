package dev.usetroupe.android.core.design

import android.content.Context
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import com.caverock.androidsvg.SVG
import org.json.JSONArray
import org.json.JSONObject

/** An agent's brand colour per theme, with an optional two-stop gradient (`AgentBrandColor`). */
@Immutable
data class AgentBrand(
    val light: String,
    val dark: String,
    val gradientLight: Pair<String, String>? = null,
    val gradientDark: Pair<String, String>? = null,
)

/** One entry of Troupe's registry overlay (`AcpAgentOverride`): a logo and a brand colour. */
@Immutable
data class AgentLogoOverride(val icon: String? = null, val brand: AgentBrand? = null)

/**
 * What an agent's glyph draws, resolved the way `EntryGlyph` (`launcher/pickers.tsx:411-470`) and
 * the icon catalog (`lib/agents/agent-icon-catalog.ts`) resolve it: the stored config's own
 * [customSvg] first, then the catalog logo for [templateId] (the host overlay's icon, else the
 * bundled `acp/<id>.svg`), else nothing and the caller draws its placeholder.
 *
 * [host] is the host's `get_acp_agent_overlay` entry for [templateId]. Without one the bundled
 * seed (`acp/troupe.json`, the PWA's first-paint overlay) applies to that agent.
 */
@Immutable
data class AgentLogoSpec(
    val templateId: String?,
    val customSvg: String? = null,
    val host: AgentLogoOverride? = null,
)

/** The PWA's bundled logos: `src/renderer/assets/agent-icons/acp`, copied into this module's assets. */
internal class AgentLogoCatalog(
    private val bundled: Map<String, String>,
    private val seed: Map<String, AgentLogoOverride>,
) {
    /** The SVG text and brand to draw, or null for the placeholder. */
    fun resolve(spec: AgentLogoSpec): Pair<String, AgentBrand?>? {
        val id = spec.templateId?.takeIf { it.isNotBlank() }
        val presentation = id?.let { spec.host ?: seed[it] }
        val hostIcon = presentation?.icon?.let(::sanitizeAgentSvg)
        val catalogSvg = id?.let { hostIcon ?: bundled[it] }
        val custom = spec.customSvg?.let(::sanitizeAgentSvg)
        val svg = custom ?: catalogSvg ?: return null
        // A picked catalog logo keeps its brand; an uploaded one keeps `currentColor`.
        val isCatalogLogo = svg == catalogSvg || (id != null && svg == bundled[id])
        val brand = presentation?.brand?.takeIf { isCatalogLogo && svg.contains(CURRENT_COLOR, ignoreCase = true) }
        return svg to brand
    }

    companion object {
        private const val DIR = "agent-icons/acp"

        @Volatile private var loaded: AgentLogoCatalog? = null

        fun get(context: Context): AgentLogoCatalog =
            loaded ?: synchronized(this) { loaded ?: load(context.applicationContext).also { loaded = it } }

        private fun load(context: Context): AgentLogoCatalog {
            val assets = context.assets
            fun read(name: String): String? =
                runCatching { assets.open("$DIR/$name").bufferedReader().use { it.readText() } }.getOrNull()
            val manifest = read("manifest.json")?.let(::JSONArray) ?: JSONArray()
            val bundled = HashMap<String, String>()
            for (i in 0 until manifest.length()) {
                val entry = manifest.optJSONObject(i) ?: continue
                val svg = read(entry.optString("file")) ?: continue
                bundled[entry.optString("id")] = svg
            }
            val overrides = read("troupe.json")?.let(::JSONObject)?.optJSONArray("overrides") ?: JSONArray()
            val seed = HashMap<String, AgentLogoOverride>()
            for (i in 0 until overrides.length()) {
                val entry = overrides.optJSONObject(i) ?: continue
                val id = entry.optString("id").takeIf { it.isNotEmpty() && it !in seed } ?: continue
                seed[id] = AgentLogoOverride(
                    icon = entry.optString("icon").takeIf { it.isNotEmpty() },
                    brand = entry.optJSONObject("brandColor")?.let(::brandOf),
                )
            }
            return AgentLogoCatalog(bundled, seed)
        }

        private fun brandOf(json: JSONObject): AgentBrand? {
            val gradient = json.optJSONObject("gradient")
            return parseAgentBrand(
                light = json.optString("light"),
                dark = json.optString("dark"),
                gradientLight = gradient?.optJSONArray("light")?.let { listOf(it.optString(0), it.optString(1)) },
                gradientDark = gradient?.optJSONArray("dark")?.let { listOf(it.optString(0), it.optString(1)) },
            )
        }
    }
}

internal const val CURRENT_COLOR = "currentColor"
private val HEX = Regex("^#[0-9A-Fa-f]{6}$")

/**
 * A brand from wire strings, checked as `agent-overlay.ts` `parseBrandColor` checks it: both
 * colours `#rrggbb`, and a gradient only when both stop pairs are. Null when the colours fail.
 */
fun parseAgentBrand(
    light: String?,
    dark: String?,
    gradientLight: List<String>? = null,
    gradientDark: List<String>? = null,
): AgentBrand? {
    if (light == null || dark == null || !HEX.matches(light) || !HEX.matches(dark)) return null
    fun stops(pair: List<String>?) = pair?.takeIf { it.size == 2 && it.all(HEX::matches) }?.let { it[0] to it[1] }
    val gl = stops(gradientLight)
    val gd = stops(gradientDark)
    return if (gl != null && gd != null) AgentBrand(light, dark, gl, gd) else AgentBrand(light, dark)
}

/** Elements `sanitize-agent-icon.ts` forbids; an SVG carrying one is refused here. */
private val FORBIDDEN = Regex("<\\s*(style|image|a|foreignObject|script)\\b|<!DOCTYPE|<!ENTITY", RegexOption.IGNORE_CASE)

/** Largest SVG text drawn; a logo is a few kilobytes. */
internal const val MAX_SVG_CHARS = 64 * 1024

/**
 * Host or user SVG text, or null when it is not one plain `<svg>`. The web strips forbidden
 * elements with DOMPurify; this refuses the whole icon instead, so the placeholder shows.
 * AndroidSVG fetches nothing on its own (no external file resolver is registered).
 */
internal fun sanitizeAgentSvg(svg: String): String? {
    val text = svg.trim()
    if (text.length > MAX_SVG_CHARS || FORBIDDEN.containsMatchIn(text)) return null
    return text.takeIf { it.contains("<svg", ignoreCase = true) }
}

/**
 * The SVG with its colours applied (`AgentGlyph.tsx`, `agentBrandProps`, `withBrandGradient`):
 * `currentColor` becomes the brand colour for this theme, else [tint]; a gradient brand fills
 * every path from a bottom-left to top-right gradient.
 */
internal fun paint(svg: String, brand: AgentBrand?, dark: Boolean, tint: Color): String {
    val color = brand?.let { if (dark) it.dark else it.light } ?: hex(tint)
    val coloured = svg.replace(Regex(CURRENT_COLOR, RegexOption.IGNORE_CASE), color)
    val stops = brand?.let { if (dark) it.gradientDark else it.gradientLight } ?: return coloured
    val defs = "<defs><linearGradient id=\"agent-brand\" x1=\"0\" y1=\"1\" x2=\"1\" y2=\"0\">" +
        "<stop offset=\"0\" stop-color=\"${stops.first}\"/><stop offset=\"1\" stop-color=\"${stops.second}\"/>" +
        "</linearGradient></defs><style>path{fill:url(#agent-brand)}</style>"
    val end = Regex("<svg\\b[^>]*>").find(coloured)?.range?.last?.plus(1) ?: return coloured
    return coloured.substring(0, end) + defs + coloured.substring(end)
}

/** Fills the room it gets. AndroidSVG draws one with a width and a height at that many pixels, in the corner. */
internal fun SVG.scalable(): SVG = apply {
    if (documentViewBox == null && documentWidth > 0f && documentHeight > 0f) setDocumentViewBox(0f, 0f, documentWidth, documentHeight)
    setDocumentWidth("100%")
    setDocumentHeight("100%")
}

internal fun hex(color: Color): String = "#%06X".format(color.toArgb() and 0xFFFFFF)

/**
 * An agent's logo at [size] (`AgentGlyph.tsx`, `EntryGlyph`). A single-colour logo without a
 * brand takes [tint]; its alpha applies to the whole glyph, as `text-foreground/80` does to
 * `currentColor`. With no logo to draw, or one AndroidSVG cannot parse, [placeholder] draws.
 */
@Composable
fun AgentLogo(
    spec: AgentLogoSpec,
    size: Dp,
    modifier: Modifier = Modifier,
    tint: Color = TroupeTheme.colors.foreground.copy(alpha = 0.8f),
    placeholder: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val dark = TroupeTheme.colors.isDark
    val ink = tint.copy(alpha = 1f)
    val px = with(LocalDensity.current) { size.roundToPx() }
    val logo = remember(spec, dark, ink, context) {
        val key = Triple(spec, dark, ink)
        readLogos[key] ?: readLogo(context, spec, dark, ink).also { readLogos.put(key, it) }
    }
    val image = remember(logo, px) { logo.picture(px) }
    if (image == null) {
        placeholder()
        return
    }
    Image(image, contentDescription = null, modifier = modifier.size(size), alpha = if (logo.tinted) tint.alpha else 1f)
}

/** A logo ready to draw; [svg] is null when there is none or it cannot be read. */
private class ReadLogo(private val svg: SVG?, val tinted: Boolean) {
    private val pictures = HashMap<Int, ImageBitmap>()
    private var failures = 0

    /** Drawn once for each size. It may fail once, since the phone may only have been busy: a file without an end costs its time in each try. */
    fun picture(px: Int): ImageBitmap? {
        pictures[px]?.let { return it }
        if (svg == null || failures == 2) return null
        return svg.draw(px).also { if (it == null) failures++ else pictures[px] = it }
    }
}

/**
 * Every row of a chat list has a logo, and a list has few agents: each one is read once, and drawn once for each
 * size. As shapes it would be drawn again in each frame of a moving page, and a [tinted][ReadLogo.tinted] one, whose
 * shapes can overlap, in a buffer of its own to fade it. Only the main thread asks.
 */
private val readLogos = LruCache<Triple<AgentLogoSpec, Boolean, Color>, ReadLogo>(64)

private fun readLogo(context: Context, spec: AgentLogoSpec, dark: Boolean, ink: Color): ReadLogo {
    val (text, brand) = AgentLogoCatalog.get(context).resolve(spec) ?: return ReadLogo(null, tinted = false)
    return ReadLogo(readSvg(paint(text, brand, dark, ink)), tinted = brand == null && text.contains(CURRENT_COLOR, ignoreCase = true))
}
