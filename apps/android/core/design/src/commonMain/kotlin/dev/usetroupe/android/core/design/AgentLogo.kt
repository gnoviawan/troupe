package dev.usetroupe.android.core.design

import androidx.collection.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import kotlin.concurrent.Volatile
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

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
    private val files = bundled.values.toSet() + seed.values.mapNotNull { it.icon?.trim() }

    /** Whether nothing from outside has a part in it. */
    fun isBundled(spec: AgentLogoSpec): Boolean = resolve(spec)?.let { (svg, _) -> svg in files } ?: true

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

        /** Two threads that ask at once both read the files, and find the same in them. */
        fun get(assets: Assets): AgentLogoCatalog = loaded ?: load(assets).also { loaded = it }

        private fun load(assets: Assets): AgentLogoCatalog {
            val manifest = assets.text("$DIR/manifest.json")?.let { json.decodeFromString<List<ManifestEntry>>(it) }.orEmpty()
            val bundled = HashMap<String, String>()
            for (entry in manifest) bundled[entry.id] = assets.text("$DIR/${entry.file}") ?: continue
            val overlay = assets.text("$DIR/troupe.json")?.let { json.decodeFromString<SeedOverlay>(it) }
            val seed = HashMap<String, AgentLogoOverride>()
            for (entry in overlay?.overrides.orEmpty()) {
                if (entry.id in seed) continue
                seed[entry.id] = AgentLogoOverride(entry.icon, entry.brandColor?.run { parseAgentBrand(light, dark, gradient?.light, gradient?.dark) })
            }
            return AgentLogoCatalog(bundled, seed)
        }

        private val json = Json { ignoreUnknownKeys = true }
    }
}

/** `manifest.json`: a bundled logo and its file. */
@Serializable
private class ManifestEntry(val id: String, val file: String)

/** `troupe.json`, the part of it that says how agents look. */
@Serializable
private class SeedOverlay(val overrides: List<Entry> = emptyList()) {
    @Serializable
    class Entry(val id: String, val icon: String? = null, val brandColor: Brand? = null)

    @Serializable
    class Brand(val light: String? = null, val dark: String? = null, val gradient: Gradient? = null)

    @Serializable
    class Gradient(val light: List<String>? = null, val dark: List<String>? = null)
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
 * What draws it fetches nothing on its own.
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

internal fun hex(color: Color): String = "#" + (color.toArgb() and 0xFFFFFF).toString(16).uppercase().padStart(6, '0')

/**
 * An agent's logo at [size] (`AgentGlyph.tsx`, `EntryGlyph`). A single-colour logo without a
 * brand takes [tint]; its alpha applies to the whole glyph, as `text-foreground/80` does to
 * `currentColor`. With no logo to draw, or one that cannot be read, [placeholder] draws.
 */
@Composable
fun AgentLogo(
    spec: AgentLogoSpec,
    size: Dp,
    modifier: Modifier = Modifier,
    tint: Color = TroupeTheme.colors.foreground.copy(alpha = 0.8f),
    placeholder: @Composable () -> Unit,
) {
    val assets = rememberAssets()
    val dark = TroupeTheme.colors.isDark
    val ink = tint.copy(alpha = 1f)
    val px = with(LocalDensity.current) { size.roundToPx() }
    val key = LogoKey(spec, dark, ink, px)
    val logo = rememberLogo(key, isBundled = { AgentLogoCatalog.get(assets).isBundled(spec) }) {
        val read = key.copy(px = 0)
        (readLogos[read] ?: readLogo(assets, spec, dark, ink).also { readLogos.put(read, it) }).picture(px)
    }
    when {
        logo == null -> Spacer(modifier.size(size))
        logo.image == null -> placeholder()
        else -> Image(logo.image, contentDescription = null, modifier = modifier.size(size), alpha = if (logo.tinted) tint.alpha else 1f)
    }
}

/** All that a logo's pixels depend on. */
internal data class LogoKey(val spec: AgentLogoSpec, val dark: Boolean, val ink: Color, val px: Int)

/** The pixels of a logo; without an [image] there is none, or it cannot be read. */
internal class LogoPicture(val image: ImageBitmap?, val tinted: Boolean)

/**
 * What [draw] gives, or null as long as the phone is still drawing. All calls for logos that are bundled come one
 * after the other, and so do all for the others.
 */
@Composable
internal expect fun rememberLogo(key: LogoKey, isBundled: () -> Boolean, draw: () -> LogoPicture): LogoPicture?

/** A logo ready to draw; [svg] is null when there is none or it cannot be read. */
private class ReadLogo(private val svg: Svg?, private val tinted: Boolean) {
    private val pictures = HashMap<Int, LogoPicture>()
    private var failures = 0

    /** Drawn once for each size. It may fail once, since the phone may only have been busy: a file without an end costs its time in each try. */
    fun picture(px: Int): LogoPicture {
        pictures[px]?.let { return it }
        val image = if (svg == null || failures >= 2) null else svg.draw(px, px)
        return LogoPicture(image, tinted).also { if (image == null) failures++ else pictures[px] = it }
    }
}

/**
 * Every row of a chat list has a logo, and a list has few agents: each one is read once, and drawn once for each
 * size. As shapes it would be drawn again in each frame of a moving page, and a [tinted][ReadLogo.tinted] one, whose
 * shapes can overlap, in a buffer of its own to fade it. Only [rememberLogo] asks.
 */
private val readLogos = LruCache<LogoKey, ReadLogo>(64)

private fun readLogo(assets: Assets, spec: AgentLogoSpec, dark: Boolean, ink: Color): ReadLogo {
    val catalog = AgentLogoCatalog.get(assets)
    val (text, brand) = catalog.resolve(spec) ?: return ReadLogo(null, tinted = false)
    return ReadLogo(readSvg(paint(text, brand, dark, ink), catalog.isBundled(spec)), tinted = brand == null && text.contains(CURRENT_COLOR, ignoreCase = true))
}
