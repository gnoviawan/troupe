package dev.usetroupe.android.core.design

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt
import org.jetbrains.skia.Path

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

    /**
     * What Skia does again for each shape that names it: a gradient, a pattern, a mask. Its shapes lie in [room],
     * enlarged by [scale] at most; without a room it has none, or their unit is the shape that names it.
     */
    private class Server(val cost: Int, val room: Box?, val scale: Double)

    private val servers = HashMap<String, Server>()

    /** Until the page itself is written, only what is in here can be named. */
    private var gradients: Set<String>? = emptySet()
    private var inClip = false
    private var layers = 0

    /** The same of the server that is being written. */
    private var room: Box? = null
    private var scale = 0.0

    /** What a tag has from those around it. [width] and [height] are the room that a percentage is a part of. */
    private class Place(
        val lettering: Lettering,
        val matrix: Matrix,
        val width: Double,
        val height: Double,
        val fill: Server? = null,
        val stroke: Server? = null,
        val hasLine: Boolean = false,
        val line: Double = 1.0,
        val miter: Double = 4.0,
        val depth: Int = 1,
    )

    /** In the place of [tag], once its own words count. */
    private fun Place.inside(tag: SvgTag, move: Matrix = Matrix.Same): Place {
        if (depth > MAX_DEPTH) throw TooMuch()
        meter.read(tag)
        val says = tag.attributes
        val matrix = matrix * (says["transform"]?.let(::matrix) ?: Matrix.Same) * move
        // Also where nothing is drawn: a number that Skia cannot hold here is none in what is within either.
        if (!(matrix.scale <= (if (gradients == null) MOST_SCALE else MOST_MOVE) && largest(abs(matrix.e), abs(matrix.f)) <= MOST_MOVE)) throw TooMuch()
        return Place(
            lettering.inside(tag),
            matrix,
            width,
            height,
            server(says["fill"], fill),
            server(says["stroke"], stroke),
            says["stroke"]?.trim()?.takeIf { it != "inherit" }?.let { it != "none" } ?: hasLine,
            says["stroke-width"]?.let { size("stroke-width", it) } ?: line,
            says["stroke-miterlimit"]?.let { size("stroke-miterlimit", it) } ?: miter,
            depth + 1,
        )
    }

    private fun server(paint: String?, before: Server?): Server? = if (paint == null || paint.trim() == "inherit") before else serverOf(paint)

    private fun serverOf(value: String): Server? {
        val id = named(value) ?: return null
        // Also one that is not written yet, which would be itself or one that leads back here.
        if (gradients?.contains(id) == false) throw TooMuch()
        return servers[id]
    }

    private fun Place.size(key: String, value: String): Double? = length(
        value,
        when (key) {
            in ACROSS -> width
            in DOWN -> height
            else -> sqrt((width * width + height * height) / 2)
        },
        lettering.size.toDouble(),
        meter,
    )

    private fun matrix(transform: String): Matrix? = Matrix.read(transform, meter)

    fun written(): String {
        val attributes = root.attributes
        // As a browser takes one that does not say.
        val box = box(attributes) ?: listOf(0.0, 0.0, root.pixels("width")?.toDouble() ?: 300.0, root.pixels("height")?.toDouble() ?: 150.0)
        val (x, y, width, height) = box
        val filled = attributes["preserveAspectRatio"]?.takeIf(::fills)
        val scale = 1 / if (filled == null) max(width, height) else min(width, height)
        val page = Place(Lettering(meter), Matrix.scaled(scale) * Matrix.moved(-x, -y), width, height)
        put("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100%\" height=\"100%\" viewBox=\"${box.joinToString(" ")}\"")
        attributes["preserveAspectRatio"]?.let { say("preserveAspectRatio", it) }
        put("><defs>")
        val all = root.all().filter { it.name in SERVERS }.toList()
        // The others may name a gradient, and nothing else.
        all.filter { it.name in GRADIENTS }.forEach { gradient(it) }
        gradients = servers.keys.toSet()
        all.filter { it.name !in GRADIENTS }.forEach { server(it, page) }
        gradients = null
        put("</defs>")
        val whole = SvgTag("g", attributes - PLACES - SIZE)
        page.inside(whole).let { place -> tag("g", whole.attributes, place) { root.children.forEach { write(it, place) } } }
        put("</svg>")
        return out.toString()
    }

    private fun box(attributes: Map<String, String>): List<Double>? = attributes["viewBox"]?.let { numbers(it, meter) }?.takeIf { it.size == 4 && it[2] > 0 && it[3] > 0 }

    /** One that enlarges the longer side too, or the sides unlike each other. */
    private fun fills(ratio: String) = "none" in ratio || "slice" in ratio

    private fun gradient(tag: SvgTag) = server(tag, tag.name, GRADIENT_WORK, ofBox = false) { whole ->
        whole.attributes.forEach { (key, value) -> if (key in OF_GRADIENT) say(key, value) }
        put(">")
        for (stop in whole.children.filter { it.name == "stop" }) {
            put("<stop")
            stop.attributes.forEach { (key, value) -> if (key in OF_GRADIENT) say(key, value) }
            put("/>")
        }
    }

    /**
     * Skia works out the outline of a clip, for some of a few hundred characters in seconds. A mask it only draws, so
     * a clip is written as one, all white. Whatever is in a server starts from the usual paint and not from that of
     * the shape that names it, which would be the server itself.
     */
    private fun server(tag: SvgTag, page: Place) {
        inClip = tag.name == "clipPath"
        val units = when (tag.name) {
            "clipPath" -> "clipPathUnits"
            "mask" -> "maskContentUnits"
            else -> "patternContentUnits"
        }
        val whole = withInherited(tag)
        // Its shapes would be as large as a tile of it, and that is anything.
        if (tag.name == "pattern" && "viewBox" in whole.attributes) throw TooMuch()
        val ofBox = whole.attributes[units]?.trim() == "objectBoundingBox"
        server(tag, if (inClip) "mask" else tag.name, 0, ofBox) {
            if (inClip) {
                put(" maskUnits=\"userSpaceOnUse\" x=\"-1000000\" y=\"-1000000\" width=\"2000000\" height=\"2000000\"")
                if (ofBox) put(" maskContentUnits=\"objectBoundingBox\"")
            } else {
                whole.attributes.forEach { (key, value) -> if (key in OF_SERVER) say(key, value) }
            }
            val turned = whole.attributes["patternTransform"]?.takeIf { tag.name == "pattern" }?.let(::matrix) ?: Matrix.Same
            if (turned !== Matrix.Same) say("patternTransform", turned.written())
            put("><g fill=\"${if (inClip) "#fff" else "#000"}\" fill-opacity=\"1\" fill-rule=\"nonzero\" stroke=\"none\" visibility=\"visible\">")
            val start = Place(Lettering(meter), turned, if (ofBox) 1.0 else page.width, if (ofBox) 1.0 else page.height)
            val group = SvgTag("g", whole.attributes - PLACES - SIZE - if (inClip) emptySet() else setOf("transform"))
            start.inside(group).let { place -> tag("g", group.attributes, place) { whole.children.forEach { write(it, place) } } }
            put("</g>")
        }
        inClip = false
    }

    private inline fun server(tag: SvgTag, name: String, drawing: Int, ofBox: Boolean, inside: (whole: SvgTag) -> Unit) {
        val id = tag.attributes["id"]?.takeIf(ID::matches) ?: return
        room = null
        scale = 0.0
        val cost = drawing + meter.spentOn {
            put("<$name id=\"$id\"")
            inside(withInherited(tag))
            put("</$name>")
        }
        // The shape that names it lies near, so what is a few times as large does too.
        if (ofBox && !((room?.reach ?: 0.0) <= MOST_OF_BOX && scale <= MOST_SCALE)) throw TooMuch()
        val own = room?.takeIf { !ofBox }
        val before = servers[id]
        servers[id] = if (before == null) Server(cost, own, scale) else Server(max(cost, before.cost), before.room?.with(own) ?: own, max(scale, before.scale))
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

    /** Counts its depth in what is written, so through copies too, and one of itself comes to an end. */
    private fun write(tag: SvgTag, around: Place) {
        meter.read(tag)
        when (KINDS[tag.name] ?: return) {
            Kind.Shape -> shape(tag, around)
            Kind.Group -> around.inside(tag).let { place -> tag("g", tag.attributes, place) { tag.children.forEach { write(it, place) } } }
            Kind.Drawing -> drawing(tag, tag.attributes, around)
            Kind.Words -> SvgTag("g", tag.attributes - PLACES).let { group ->
                val place = around.inside(group)
                tag("g", group.attributes, place) {
                    writtenOut(tag, place.lettering) { said, path -> outline(SvgTag("path", said - "transform"), path, place, paid = true) }
                }
            }
            Kind.Copy -> {
                val target = tag.target() ?: return
                val move = Matrix.moved(around.size("x", tag.attributes["x"] ?: "0") ?: 0.0, around.size("y", tag.attributes["y"] ?: "0") ?: 0.0)
                val group = SvgTag("g", tag.attributes - PLACES - SIZE)
                val place = around.inside(group, move)
                val moved = (group.attributes["transform"]?.let(::matrix) ?: Matrix.Same) * move
                tag("g", group.attributes + ("transform" to moved.written()), place) {
                    if (target.name == "symbol") {
                        drawing(target, target.attributes - PLACES + tag.attributes.filterKeys { it in SIZE }, place)
                    } else {
                        write(target, place)
                    }
                }
            }
        }
    }

    /** An `svg` in the file, or a `symbol`: a room of its own with its own units. */
    private fun drawing(tag: SvgTag, says: Map<String, String>, around: Place) {
        fun size(key: String, usual: String) = around.size(key, says[key] ?: usual) ?: around.size(key, usual)!!
        val x = size("x", "0")
        val y = size("y", "0")
        val width = size("width", "100%")
        val height = size("height", "100%")
        if (!(width > 0 && height > 0)) return
        if (MASKED.any { says[it]?.trim() !in setOf(null, "none") }) throw TooMuch()
        near(around.matrix.of(Box(x, y, x + width, y + height)), around.matrix.scale)
        val box = box(says) ?: listOf(0.0, 0.0, width, height)
        val scales = listOf(width / box[2], height / box[3])
        val scale = if (says["preserveAspectRatio"]?.let(::fills) == true) scales.max() else scales.min()
        val plain = SvgTag(tag.name, says - PLACES - SIZE - "transform" - "viewBox")
        val inner = around.inside(plain, Matrix.moved(x, y) * Matrix.scaled(scale) * Matrix.moved(-box[0], -box[1]))
        val place = with(inner) { Place(lettering, matrix, box[2], box[3], fill, stroke, hasLine, line, miter, depth) }
        val room = mapOf("x" to "$x", "y" to "$y", "width" to "$width", "height" to "$height", "viewBox" to box.joinToString(" "))
        tag("svg", plain.attributes + room, place) { tag.children.forEach { write(it, place) } }
    }

    private fun shape(tag: SvgTag, around: Place) {
        fun size(key: String) = tag.attributes[key]?.let { around.size(key, it) } ?: 0.0
        fun round(x: Double, y: Double) = Box(size("cx") - x, size("cy") - y, size("cx") + x, size("cy") + y)
        val box = when (tag.name) {
            "path" -> return outline(tag, tag.attributes["d"] ?: return, around)
            "polyline", "polygon" -> {
                val points = numbers(tag.attributes["points"] ?: return, meter)
                if (points.size < 4) return
                val path = points.chunked(2).filter { it.size == 2 }.joinToString("L", "M", if (tag.name == "polygon") "Z" else "") { "${it[0]} ${it[1]}" }
                return outline(tag, path, around)
            }
            "rect" -> Box(size("x"), size("y"), size("x") + size("width"), size("y") + size("height"))
            "circle" -> round(size("r"), size("r"))
            "ellipse" -> max(size("rx"), size("ry")).let { round(it, it) }
            else -> Box(size("x1"), size("y1"), size("x2"), size("y2"))
        }
        val place = around.inside(tag)
        drawn(box, place)
        tag(tag.name, tag.attributes - "d", place) {}
    }

    /** @param paid for letters, which have their price already */
    private fun outline(tag: SvgTag, path: String, around: Place, paid: Boolean = false) {
        if (path.length > MOST_VALUE) throw TooMuch()
        val read = runCatching { Path.makeFromSVGString(path) }.getOrNull() ?: return
        if (!read.isFinite) throw TooMuch()
        val place = around.inside(tag)
        drawn(with(read.bounds) { Box(left.toDouble(), top.toDouble(), right.toDouble(), bottom.toDouble()) }, place)
        tag("path", tag.attributes - "d", place, path, paid) {}
    }

    /**
     * Skia takes the longer over a line or a curve the longer it is in pixels, seen or not. So a shape may not lie far
     * from the picture, nor may what fills it.
     */
    private fun drawn(box: Box, place: Place) {
        val line = if (place.hasLine && !inClip) abs(place.line) * largest(1.0, place.miter) else 0.0
        near(place.matrix.of(box.wider(line)), place.matrix.scale)
        for (server in listOfNotNull(place.fill, place.stroke)) use(server, place)
    }

    private fun use(server: Server, place: Place) {
        meter.spend(server.cost)
        server.room?.let { near(place.matrix.of(it), place.matrix.scale * server.scale) }
    }

    private fun near(box: Box, large: Double) {
        if (gradients == null) {
            if (!(box.reach <= MOST_REACH && large <= MOST_SCALE)) throw TooMuch()
        } else {
            // In a server it only counts what the shapes that name it make of it.
            if (!(box.reach < Double.POSITIVE_INFINITY)) throw TooMuch()
            room = box.with(room)
            scale = max(scale, large)
        }
    }

    /** @param place in it, so with its own `transform` */
    private inline fun tag(name: String, attributes: Map<String, String>, place: Place, outline: String? = null, paid: Boolean = false, inside: () -> Unit) {
        val masks = MASKED.mapNotNull { attributes[it]?.trim() }.filter { it != "none" }
        // Skia draws such a tag aside first, in a picture as large as the whole one, and those within each other are all kept.
        val seeThrough = if (attributes["opacity"]?.trim() in OPAQUE) 0 else 1
        val own = masks.size * 2 + seeThrough
        meter.spend(TAG_WORK + seeThrough * LAYER_WORK + masks.size * MASK_WORK)
        masks.forEach { mask -> serverOf(mask)?.let { use(it, place) } }
        layers += own
        if (layers > MOST_LAYERS) throw TooMuch()
        // One attribute for both: the clip goes to a tag around this one, in whose room it then lies.
        val both = masks.size == 2
        if (both) {
            put("<g")
            say(attributes.filterKeys { it == "transform" || it == "clip-path" }, place)
            put(">")
        }
        put("<$name")
        say(if (both) attributes - "transform" - "clip-path" else attributes, place)
        if (outline != null) if (paid) out.append(" d=\"").append(outline).append('"') else say("d", outline)
        put(">")
        inside()
        put("</$name>")
        if (both) put("</g>")
        layers -= own
    }

    private fun say(attributes: Map<String, String>, place: Place) {
        for ((key, value) in attributes) {
            if (key !in OF_SHAPE || (inClip && key in OF_PAINT)) continue
            // Numbers are written as they were read, so what is drawn is what was looked at.
            when (key) {
                "transform" -> matrix(value)?.let { say(key, it.written()) }
                in ACROSS, in DOWN, in OTHER_SIZES -> place.size(key, value)?.let { say(key, "$it") }
                "clip-path" -> say("mask", value)
                "clip-rule" -> if (inClip) say("fill-rule", value)
                else -> say(key, value)
            }
        }
    }

    private fun say(key: String, value: String) {
        if (value.length > MOST_VALUE) throw TooMuch()
        val said = if (value.contains("url", ignoreCase = true)) "url(#${named(value) ?: return})" else value
        put(" $key=\"")
        put(said.replace("&", "&amp;").replace("<", "&lt;").replace("\"", "&quot;"))
        put("\"")
    }

    /** Behind copies the same words are read again and again. */
    private fun SvgMeter.read(tag: SvgTag) = spend(tag.attributes.values.sumOf { it.length })

    private fun named(value: String): String? = REFERENCE.find(value)?.groupValues?.get(1)

    private fun put(text: String) {
        meter.spend(text.length * CHAR_WORK)
        out.append(text)
    }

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
        const val MOST_COPIES = 8

        /** In pictures: how far from its corner a shape may lie, how large a unit may get, how far tags may move each other. */
        const val MOST_REACH = 100.0
        const val MOST_SCALE = 15.0
        const val MOST_MOVE = 1e6

        /** In boxes. */
        const val MOST_OF_BOX = 4.0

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

private val ACROSS = setOf("x", "width", "cx", "rx", "x1", "x2")
private val DOWN = setOf("y", "height", "cy", "ry", "y1", "y2")
private val OTHER_SIZES = setOf("r", "stroke-width", "stroke-miterlimit")

/** What Skia is told of a shape. Without `stroke-dasharray`: a short dash on a long line is any amount of work, so lines are whole. */
private val OF_SHAPE = ACROSS + DOWN + OTHER_SIZES + setOf(
    "viewBox", "preserveAspectRatio", "transform", "fill", "fill-opacity", "fill-rule", "stroke", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "opacity", "color", "display", "visibility", "clip-path", "clip-rule", "mask",
)
private val OF_GRADIENT = setOf(
    "x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy", "gradientUnits", "gradientTransform", "spreadMethod", "offset", "stop-color", "stop-opacity", "color",
)
private val OF_SERVER = setOf("x", "y", "width", "height", "patternUnits", "patternContentUnits", "maskUnits", "maskContentUnits", "mask-type")

/** What a tag or a rule may say; the rest is forgotten as it is read. */
internal val KNOWN = OF_SHAPE + OF_GRADIENT + OF_SERVER + FONT +
    setOf("d", "points", "id", "class", "style", "href", "xlink:href", "dx", "dy", "patternTransform", "clipPathUnits")
