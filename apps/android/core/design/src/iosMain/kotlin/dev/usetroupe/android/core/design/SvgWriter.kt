package dev.usetroupe.android.core.design

/**
 * The file as Skia draws it: flat, and short enough to be drawn at once ([SvgMeter]). It also says things the way
 * Skia knows them: what a style sheet says as attributes, words as the outlines of their letters, `use` and
 * `symbol` as the shapes they stand for. The root fills the room it gets.
 */
internal fun skiaSvg(root: SvgTag): String {
    val meter = SvgMeter()
    return SvgWriter(SvgSheet(root, meter).applied(), meter).written()
}

private class SvgWriter(private val root: SvgTag, private val meter: SvgMeter) {
    private val out = StringBuilder()
    private val named = HashMap<String, SvgTag>().also { all -> root.all().forEach { tag -> tag.attributes["id"]?.let { all[it] = tag } } }

    /** What Skia does again for each shape that names it: a gradient, a pattern, a mask, by its id. */
    private val costs = HashMap<String, Int>()

    /** Until the page itself is written, only what is in here can be named. */
    private var gradients: Set<String>? = emptySet()
    private var inClip = false
    private var layers = 0

    /** What a shape here is filled and lined with, in the cost of drawing that once. */
    private class Paint(val fill: Int, val stroke: Int)

    fun written(): String {
        val room = mapOf("width" to "100%", "height" to "100%") + listOfNotNull(root.viewBox()?.let { "viewBox" to it }) +
            root.attributes.filterKeys { it == "preserveAspectRatio" }
        put("<svg xmlns=\"http://www.w3.org/2000/svg\"")
        attributes(room)
        put("><defs>")
        val servers = root.all().filter { it.name in SERVERS }.toList()
        // The others may name a gradient, and nothing else.
        servers.filter { it.name in GRADIENTS }.forEach { gradient(it) }
        gradients = costs.keys.toSet()
        servers.filter { it.name !in GRADIENTS }.forEach { server(it) }
        gradients = null
        put("</defs>")
        tag("g", root.attributes - PLACES - SIZE) {
            children(root, Lettering(meter).inside(root), paintOf(root.attributes, Paint(0, 0)), depth = 1)
        }
        put("</svg>")
        return out.toString()
    }

    private fun gradient(tag: SvgTag) = server(tag, tag.name, GRADIENT_WORK) { whole ->
        attributes(whole.attributes)
        put(">")
        whole.children.forEach { if (it.name == "stop") tag("stop", it.attributes) {} }
    }

    /**
     * Skia works out the outline of a clip, for some of a few hundred characters in seconds. A mask it only draws, so
     * a clip is written as one, all white. Whatever is in a server starts from the usual paint and not from that of
     * the shape that names it, which would be the server itself.
     */
    private fun server(tag: SvgTag) {
        inClip = tag.name == "clipPath"
        server(tag, if (inClip) "mask" else tag.name, 0) { whole ->
            if (inClip) {
                put(" maskUnits=\"userSpaceOnUse\" x=\"-1000000\" y=\"-1000000\" width=\"2000000\" height=\"2000000\"")
                if (tag.attributes["clipPathUnits"]?.trim() == "objectBoundingBox") put(" maskContentUnits=\"objectBoundingBox\"")
            } else {
                attributes(whole.attributes)
            }
            put("><g fill=\"${if (inClip) "#fff" else "#000"}\" fill-opacity=\"1\" fill-rule=\"nonzero\" stroke=\"none\" visibility=\"visible\">")
            tag("g", whole.attributes - PLACES - SIZE) { children(whole, Lettering(meter), paintOf(whole.attributes, Paint(0, 0)), depth = 1) }
            put("</g>")
        }
        inClip = false
    }

    private inline fun server(tag: SvgTag, name: String, drawing: Int, inside: (whole: SvgTag) -> Unit) {
        val id = tag.attributes["id"]?.takeIf(ID::matches) ?: return
        val cost = drawing + meter.spentOn {
            put("<$name id=\"$id\"")
            inside(withInherited(tag))
            put("</$name>")
        }
        costs[id] = maxOf(costs[id] ?: 0, cost)
    }

    /** A gradient or a pattern can take what it does not say from another one. Here it gets it for good. */
    private fun withInherited(tag: SvgTag): SvgTag {
        var attributes = tag.attributes
        var children = tag.children
        var at = tag
        repeat(MOST_COPIES) {
            val next = at.target()?.takeIf { it.name in SERVERS } ?: return SvgTag(tag.name, attributes).also { it.children += children }
            attributes = next.attributes + attributes
            if (children.isEmpty()) children = next.children
            at = next
        }
        throw TooMuch()
    }

    private fun SvgTag.target(): SvgTag? = (attributes["href"] ?: attributes["xlink:href"])?.trim()?.takeIf { it.startsWith('#') }?.let { named[it.drop(1)] }

    private fun children(tag: SvgTag, lettering: Lettering, paint: Paint, depth: Int) = tag.children.forEach { write(it, lettering, paint, depth) }

    /** @param depth in what is written, so it counts through copies too, and one of itself comes to an end */
    private fun write(tag: SvgTag, around: Lettering, over: Paint, depth: Int) {
        if (depth > MAX_DEPTH) throw TooMuch()
        val kind = KINDS[tag.name] ?: return
        val lettering = around.inside(tag)
        val paint = paintOf(tag.attributes, over)
        when (kind) {
            Kind.Shape -> shape(tag.name, tag.attributes, paint)
            Kind.Group -> tag("g", tag.attributes) { children(tag, lettering, paint, depth + 1) }
            Kind.Drawing -> tag("svg", tag.attributes) { children(tag, lettering, paint, depth + 1) }
            Kind.Words -> tag("g", tag.attributes - PLACES) {
                writtenOut(tag, lettering) { said, path -> shape("path", said, paintOf(said, paint), path) }
            }
            Kind.Copy -> {
                val target = tag.target() ?: return
                val moved = listOfNotNull(tag.attributes["transform"], place(tag)).joinToString(" ")
                val said = tag.attributes - PLACES - SIZE + listOfNotNull(moved.takeIf { it.isNotEmpty() }?.let { "transform" to it })
                tag("g", said) {
                    if (target.name == "symbol") {
                        val size = tag.attributes.filterKeys { it in SIZE }
                        tag("svg", target.attributes - PLACES + size) {
                            children(target, lettering.inside(target), paintOf(target.attributes, paint), depth + 2)
                        }
                    } else {
                        write(target, lettering, paint, depth + 1)
                    }
                }
            }
        }
    }

    private fun place(tag: SvgTag): String? {
        val (x, y) = listOf("x", "y").map { tag.attributes[it]?.trim()?.removeSuffix("px")?.toFloatOrNull() ?: 0f }
        return if (x == 0f && y == 0f) null else "translate($x $y)"
    }

    /** @param outline of letters, which has its price already */
    private fun shape(name: String, attributes: Map<String, String>, paint: Paint, outline: String? = null) {
        meter.spend(paint.fill + paint.stroke)
        tag(name, attributes, outline) {}
    }

    private fun paintOf(attributes: Map<String, String>, over: Paint): Paint {
        fun cost(key: String, before: Int): Int {
            val value = attributes[key]?.trim() ?: return before
            return if (value == "inherit") before else costOf(value)
        }
        return Paint(cost("fill", over.fill), cost("stroke", over.stroke))
    }

    private fun costOf(value: String): Int {
        val id = named(value) ?: return 0
        // Also one that is not written yet, which would be itself or one that leads back here.
        if (gradients?.contains(id) == false) throw TooMuch()
        return costs[id] ?: 0
    }

    private inline fun tag(name: String, attributes: Map<String, String>, outline: String? = null, inside: () -> Unit) {
        val masks = MASKED.mapNotNull { attributes[it]?.trim() }.filter { it != "none" }
        // Skia draws such a tag aside first, in a picture as large as the whole one, and those within each other are all kept.
        val seeThrough = if (attributes["opacity"]?.trim() in OPAQUE) 0 else 1
        val own = masks.size * 2 + seeThrough
        meter.spend(TAG_WORK + seeThrough * LAYER_WORK + masks.sumOf { MASK_WORK + costOf(it) })
        layers += own
        if (layers > MOST_LAYERS) throw TooMuch()
        // One attribute for both: the clip goes to a tag around this one, in whose room it then lies.
        val both = masks.size == 2
        if (both) {
            put("<g")
            attributes(attributes.filterKeys { it == "transform" || it == "clip-path" })
            put(">")
        }
        put("<$name")
        attributes(if (both) attributes - "transform" - "clip-path" else attributes)
        if (outline != null) out.append(" d=\"").append(outline).append('"')
        put(">")
        inside()
        put("</$name>")
        if (both) put("</g>")
        layers -= own
    }

    private fun attributes(all: Map<String, String>) {
        for ((key, value) in all) {
            if (key !in WRITTEN || (inClip && key in OF_PAINT)) continue
            if (value.length > MOST_VALUE) throw TooMuch()
            // Written anew, so what is drawn is the one that was paid for.
            val said = if (value.contains("url", ignoreCase = true)) "url(#${named(value) ?: continue})" else value
            val name = when (key) {
                "clip-path" -> "mask"
                "clip-rule" -> if (inClip) "fill-rule" else continue
                else -> key
            }
            put(" $name=\"")
            put(escaped(said))
            put("\"")
        }
    }

    private fun named(value: String): String? = REFERENCE.find(value)?.groupValues?.get(1)

    private fun put(text: String) {
        meter.spend(text.length * CHAR_WORK)
        out.append(text)
    }

    private fun escaped(value: String) = value.replace("&", "&amp;").replace("<", "&lt;").replace("\"", "&quot;")

    private enum class Kind { Shape, Group, Drawing, Words, Copy }

    private companion object {
        /** A quarter of a million characters, fifteen of the largest logo there is. */
        const val CHAR_WORK = 8
        const val TAG_WORK = 100

        /** In 2048 by 2048 pixels, 30 times what a plain shape takes. */
        const val GRADIENT_WORK = 10_000
        const val LAYER_WORK = 2_500
        const val MASK_WORK = 15_000

        /** Each holds four bytes for each pixel. */
        const val MOST_LAYERS = 6

        /** Skia sorts the edges of a path in each line of pixels, so its time grows with the square of the length. */
        const val MOST_VALUE = 20_000
        const val MOST_COPIES = 8

        val GRADIENTS = setOf("linearGradient", "radialGradient")
        val SERVERS = GRADIENTS + setOf("pattern", "clipPath", "mask")
        val OPAQUE = setOf(null, "1", "1.0")
        val MASKED = setOf("clip-path", "mask")

        /** A clip has a shape and no paint. */
        val OF_PAINT = MASKED + setOf("fill", "fill-opacity", "fill-rule", "stroke", "opacity")

        /** Any other tag is left out with all that is in it. `defs` and `symbol` are drawn only where something names them. */
        val KINDS = listOf("path", "rect", "circle", "ellipse", "line", "polyline", "polygon").associateWith { Kind.Shape } +
            listOf("g", "a", "switch").associateWith { Kind.Group } +
            mapOf("svg" to Kind.Drawing, "text" to Kind.Words, "use" to Kind.Copy)
        val SIZE = setOf("width", "height")
        val ID = Regex("[A-Za-z_][A-Za-z0-9_.:-]*")
        val REFERENCE = Regex("""^\s*url\(\s*['"]?#([A-Za-z_][A-Za-z0-9_.:-]*)['"]?\s*\)""", RegexOption.IGNORE_CASE)
    }
}

/** They place words, and mean something else on a path or nothing at all. */
internal val PLACES = setOf("x", "y", "dx", "dy")

/** What Skia is told. Without `stroke-dasharray`: a short dash on a long line is any amount of work, so lines are whole. */
private val WRITTEN = setOf(
    "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "x1", "y1", "x2", "y2", "fx", "fy", "d", "points",
    "viewBox", "preserveAspectRatio", "transform", "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity",
    "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "opacity", "color", "display", "visibility", "clip-path", "clip-rule", "mask",
    "gradientUnits", "gradientTransform", "spreadMethod", "offset", "stop-color", "stop-opacity",
    "patternUnits", "patternContentUnits", "patternTransform", "maskUnits", "maskContentUnits", "mask-type",
)

/** What a tag or a rule may say; the rest is forgotten as it is read. */
internal val KNOWN = WRITTEN + FONT + setOf("id", "class", "style", "href", "xlink:href", "dx", "dy", "clipPathUnits")
