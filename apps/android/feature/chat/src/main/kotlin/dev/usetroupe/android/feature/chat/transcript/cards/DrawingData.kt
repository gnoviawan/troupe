package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.geometry.Offset
import dev.usetroupe.android.core.cards.CardElement
import dev.usetroupe.android.core.cards.CardValue
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.acos
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tan

/*
 * What an `Svg` holds, read from its props. Every number and path is parsed here; nothing in a
 * drawing loads or runs anything. As the desktop's `shapes.rs`.
 */

/** The shapes a drawing is made of. Each also draws alone. */
internal val ShapeNames = listOf("Circle", "Ellipse", "Rect", "Line", "Polyline", "Polygon", "Path", "SvgText", "G")

/** The most shapes one drawing holds. */
private const val MAX_SHAPES = 1000

/** The longest path or point list. */
private const val MAX_PATH = 20_000

/** How deep groups nest. */
private const val MAX_GROUPS = 16

/** A point in the drawing's own units. */
internal data class Spot(val x: Double, val y: Double)

/** One step of an outline. */
internal sealed interface Piece {
    data class Move(val to: Spot) : Piece

    data class Line(val to: Spot) : Piece

    data class Quad(val by: Spot, val to: Spot) : Piece

    data class Cubic(val from: Spot, val by: Spot, val to: Spot) : Piece

    data object Close : Piece
}

/** An affine map, written as SVG's `matrix(a b c d e f)`. */
internal data class Placing(val a: Double, val b: Double, val c: Double, val d: Double, val e: Double, val f: Double) {
    /** This one after [first]: a point goes through [first] before it. */
    infix fun after(first: Placing) = Placing(
        a * first.a + c * first.b,
        b * first.a + d * first.b,
        a * first.c + c * first.d,
        b * first.c + d * first.d,
        a * first.e + c * first.f + e,
        b * first.e + d * first.f + f,
    )

    operator fun invoke(spot: Spot): Offset =
        Offset((a * spot.x + c * spot.y + e).toFloat(), (b * spot.x + d * spot.y + f).toFloat())

    /** How many times larger it draws. */
    val growth: Double get() = sqrt(abs(a * d - b * c))

    companion object {
        val Still = Placing(1.0, 0.0, 0.0, 1.0, 0.0, 0.0)

        fun moved(x: Double, y: Double) = Still.copy(e = x, f = y)

        fun turned(degrees: Double): Placing {
            val turn = degrees * PI / 180
            return Placing(cos(turn), sin(turn), -sin(turn), cos(turn), 0.0, 0.0)
        }
    }
}

/** What a drawing holds. A later one covers an earlier one. A colour is a name the card's paint reads. */
internal sealed interface Mark {
    val at: Placing
    val opacity: Float

    data class Shape(
        val outline: List<Piece>,
        /** Null for none; empty for the colour of text. */
        val fill: String?,
        val stroke: String?,
        val width: Double,
        override val at: Placing,
        override val opacity: Float,
    ) : Mark

    data class Label(
        val words: String,
        val spot: Spot,
        val size: Double,
        val weight: Int,
        val fill: String,
        /** Which part of the words stands on [spot], from 0 for their start to 1 for their end. */
        val anchor: Float,
        override val at: Placing,
        override val opacity: Float,
    ) : Mark
}

/** The part of a drawing's plane that shows. */
internal data class ViewBox(val x: Double, val y: Double, val width: Double, val height: Double) {
    /** The drawing's units on a picture of this size: as large as fit, in the middle. */
    fun fit(wide: Double, tall: Double): Placing {
        val k = min(wide / width, tall / height)
        return Placing(k, 0.0, 0.0, k, (wide - width * k) / 2 - x * k, (tall - height * k) / 2 - y * k)
    }

    companion object {
        /** A shape alone, and a drawing that names no box, draw on this. */
        val Default = ViewBox(0.0, 0.0, 100.0, 100.0)

        fun of(written: String): ViewBox? {
            val (x, y, width, height) = numbers(written)?.takeIf { it.size == 4 } ?: return null
            return ViewBox(x, y, width, height).takeIf { width > 0 && height > 0 }
        }
    }
}

/** The marks of [shapes], and whether some were too much to draw. */
internal class Marks(shapes: List<CardElement>) {
    val all = ArrayList<Mark>()
    var cut = false
        private set

    init {
        shapes.forEach { add(it, Placing.Still, 1f, 0) }
    }

    private fun add(shape: CardElement, at: Placing, over: Float, depth: Int) {
        if (all.size >= MAX_SHAPES || depth > MAX_GROUPS || shape.text("d").length > MAX_PATH || shape.text("points").length > MAX_PATH) {
            cut = true
            return
        }
        val opacity = over * (shape.number("opacity") ?: 1.0).coerceIn(0.0, 1.0).toFloat()
        when (shape.name) {
            "G" -> {
                val own = placing(shape.text("transform")) ?: Placing.Still
                shape.children.filterIsInstance<CardElement>().forEach { add(it, at after own, opacity, depth + 1) }
            }
            "SvgText" -> all += Mark.Label(
                words = shape.text("text"),
                spot = Spot(shape.number("x") ?: 0.0, shape.number("y") ?: 0.0),
                size = (shape.number("size") ?: 12.0).coerceIn(1.0, 400.0),
                weight = when (shape.text("weight")) {
                    "medium" -> 500
                    "semibold" -> 600
                    else -> 400
                },
                fill = shape.text("fill"),
                anchor = when (shape.text("anchor")) {
                    "middle" -> 0.5f
                    "end" -> 1f
                    else -> 0f
                },
                at = at,
                opacity = opacity,
            )
            else -> {
                val (outline, solid) = outline(shape) ?: return
                fun named(prop: String) = shape[prop].let { it != null && it != CardValue.Null }
                val fill = if (named("fill")) shape.text("fill") else "".takeIf { solid && !named("stroke") }
                val stroke = if (named("stroke")) shape.text("stroke") else "".takeIf { !solid && !(shape.name == "Path" && named("fill")) }
                val width = (shape.number("strokeWidth") ?: if (solid) 1.0 else 2.0).coerceIn(0.0, 1000.0)
                all += Mark.Shape(outline, fill, stroke, width, at, opacity)
            }
        }
    }
}

/** The outline of a shape, and whether it is filled when it names no colour. */
private fun outline(shape: CardElement): Pair<List<Piece>, Boolean>? {
    fun n(prop: String) = shape.number(prop) ?: 0.0
    return when (shape.name) {
        "Circle" -> ellipse(n("cx"), n("cy"), n("r"), n("r")) to true
        "Ellipse" -> ellipse(n("cx"), n("cy"), n("rx"), n("ry")) to true
        "Rect" -> rect(n("x"), n("y"), n("width"), n("height"), n("rx")) to true
        "Line" -> listOf(Piece.Move(Spot(n("x1"), n("y1"))), Piece.Line(Spot(n("x2"), n("y2")))) to false
        "Polyline" -> points(shape.text("points"), closed = false) to false
        "Polygon" -> points(shape.text("points"), closed = true) to true
        "Path" -> pathPieces(shape.text("d")) to false
        else -> null
    }
}

/** A quarter of a circle as one cubic. */
private const val ROUND = 0.552_284_75

private fun ellipse(cx: Double, cy: Double, rx: Double, ry: Double): List<Piece> {
    if (rx <= 0 || ry <= 0) return emptyList()
    val (kx, ky) = rx * ROUND to ry * ROUND
    return listOf(
        Piece.Move(Spot(cx + rx, cy)),
        Piece.Cubic(Spot(cx + rx, cy + ky), Spot(cx + kx, cy + ry), Spot(cx, cy + ry)),
        Piece.Cubic(Spot(cx - kx, cy + ry), Spot(cx - rx, cy + ky), Spot(cx - rx, cy)),
        Piece.Cubic(Spot(cx - rx, cy - ky), Spot(cx - kx, cy - ry), Spot(cx, cy - ry)),
        Piece.Cubic(Spot(cx + kx, cy - ry), Spot(cx + rx, cy - ky), Spot(cx + rx, cy)),
        Piece.Close,
    )
}

private fun rect(x: Double, y: Double, width: Double, height: Double, corner: Double): List<Piece> {
    if (width <= 0 || height <= 0) return emptyList()
    val (right, bottom) = x + width to y + height
    val r = corner.coerceIn(0.0, min(width, height) / 2)
    if (r == 0.0) {
        return listOf(Piece.Move(Spot(x, y)), Piece.Line(Spot(right, y)), Piece.Line(Spot(right, bottom)), Piece.Line(Spot(x, bottom)), Piece.Close)
    }
    val k = r * (1 - ROUND)
    return listOf(
        Piece.Move(Spot(x + r, y)),
        Piece.Line(Spot(right - r, y)),
        Piece.Cubic(Spot(right - k, y), Spot(right, y + k), Spot(right, y + r)),
        Piece.Line(Spot(right, bottom - r)),
        Piece.Cubic(Spot(right, bottom - k), Spot(right - k, bottom), Spot(right - r, bottom)),
        Piece.Line(Spot(x + r, bottom)),
        Piece.Cubic(Spot(x + k, bottom), Spot(x, bottom - k), Spot(x, bottom - r)),
        Piece.Line(Spot(x, y + r)),
        Piece.Cubic(Spot(x, y + k), Spot(x + k, y), Spot(x + r, y)),
        Piece.Close,
    )
}

internal fun points(written: String, closed: Boolean): List<Piece> {
    val spots = numbers(written).orEmpty().chunked(2).filter { it.size == 2 }.map { (x, y) -> Spot(x, y) }
    if (spots.isEmpty()) return emptyList()
    return listOf(Piece.Move(spots[0])) + spots.drop(1).map { Piece.Line(it) } + listOfNotNull(Piece.Close.takeIf { closed })
}

/** Numbers apart by spaces or a comma. Null when there is anything else. */
private fun numbers(written: String): List<Double>? {
    val read = Numbers(written)
    val out = ArrayList<Double>()
    while (!read.atEnd()) out += read.number() ?: return null
    return out
}

/** `translate(10 0) rotate(90)`, or null when any of it is not a transform. */
internal fun placing(written: String): Placing? {
    var out = Placing.Still
    var rest = written.trim(::isGap)
    while (rest.isNotEmpty()) {
        val found = Step.matchAt(rest, 0) ?: return null
        val (name, inside) = found.destructured
        val n = numbers(inside) ?: return null
        val step = when {
            name == "matrix" && n.size == 6 -> Placing(n[0], n[1], n[2], n[3], n[4], n[5])
            name == "translate" && n.size in 1..2 -> Placing.moved(n[0], n.getOrElse(1) { 0.0 })
            name == "scale" && n.size in 1..2 -> Placing.Still.copy(a = n[0], d = n.getOrElse(1) { n[0] })
            name == "rotate" && n.size == 1 -> Placing.turned(n[0])
            name == "rotate" && n.size == 3 -> Placing.moved(n[1], n[2]) after Placing.turned(n[0]) after Placing.moved(-n[1], -n[2])
            name == "skewX" && n.size == 1 -> Placing.Still.copy(c = tan(n[0] * PI / 180))
            name == "skewY" && n.size == 1 -> Placing.Still.copy(b = tan(n[0] * PI / 180))
            else -> return null
        }
        out = out after step
        rest = rest.substring(found.value.length).trimStart(::isGap)
    }
    return out
}

private val Step = Regex("""([a-zA-Z]+)\s*\(([^()]*)\)""")

private fun isGap(char: Char): Boolean = char == ',' || char.isWhitespace()

/** Reads the numbers of a path or a list, which may touch: `1-2.5.5` is three. */
private class Numbers(private val text: String) {
    private var at = 0

    init {
        skip()
    }

    fun atEnd(): Boolean = at >= text.length

    /** The letter here, or null when something else is. */
    fun letter(): Char? = text.getOrNull(at)?.takeIf { it.isLetter() }?.also {
        at++
        skip()
    }

    fun number(): Double? {
        val found = Number.matchAt(text, at) ?: return null
        at = found.range.last + 1
        skip()
        return found.value.toDoubleOrNull()?.takeIf(Double::isFinite)
    }

    /** An arc's flag is one digit, which the next number may touch. */
    fun flag(): Boolean? = when (text.getOrNull(at)) {
        '0' -> false
        '1' -> true
        else -> null
    }?.also {
        at++
        skip()
    }

    private fun skip() {
        while (at < text.length && isGap(text[at])) at++
    }

    private companion object {
        val Number = Regex("""[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?""")
    }
}

/** SVG path data, or nothing when any of it does not parse: half a path is a wrong picture. */
internal fun pathPieces(written: String): List<Piece> = PathReader(Numbers(written)).read().orEmpty()

private class PathReader(private val read: Numbers) {
    private val out = ArrayList<Piece>()
    private var at = Spot(0.0, 0.0)
    private var start = at

    /** The last control point, which a smooth curve mirrors. */
    private var cubic: Spot? = null
    private var quad: Spot? = null

    fun read(): List<Piece>? {
        var command = read.letter() ?: return null
        if (command != 'M' && command != 'm') return null
        while (true) {
            if (!step(command)) return null
            if (read.atEnd()) return out
            val next = read.letter()
            command = when {
                next != null -> next
                command == 'Z' || command == 'z' -> return null
                // More points after a move are lines.
                command == 'M' -> 'L'
                command == 'm' -> 'l'
                else -> command
            }
        }
    }

    private fun step(command: Char): Boolean {
        val from = if (command.isLowerCase()) at else Spot(0.0, 0.0)
        fun spot(): Spot? {
            val x = read.number() ?: return null
            val y = read.number() ?: return null
            return Spot(from.x + x, from.y + y)
        }
        val (beforeCubic, beforeQuad) = cubic to quad
        cubic = null
        quad = null
        when (command.uppercaseChar()) {
            'M' -> {
                val to = spot() ?: return false
                out += Piece.Move(to)
                at = to
                start = to
            }
            'L' -> line(spot() ?: return false)
            'H' -> line(at.copy(x = from.x + (read.number() ?: return false)))
            'V' -> line(at.copy(y = from.y + (read.number() ?: return false)))
            'C' -> curve(spot() ?: return false, spot() ?: return false, spot() ?: return false)
            'S' -> curve(mirrored(beforeCubic), spot() ?: return false, spot() ?: return false)
            'Q' -> bend(spot() ?: return false, spot() ?: return false)
            'T' -> bend(mirrored(beforeQuad), spot() ?: return false)
            'A' -> {
                val rx = read.number() ?: return false
                val ry = read.number() ?: return false
                val tilt = read.number() ?: return false
                val large = read.flag() ?: return false
                val sweep = read.flag() ?: return false
                arc(rx, ry, tilt, large, sweep, spot() ?: return false)
            }
            'Z' -> {
                out += Piece.Close
                at = start
            }
            else -> return false
        }
        return true
    }

    private fun mirrored(control: Spot?): Spot = control?.let { Spot(2 * at.x - it.x, 2 * at.y - it.y) } ?: at

    private fun line(to: Spot) {
        out += Piece.Line(to)
        at = to
    }

    private fun curve(first: Spot, second: Spot, to: Spot) {
        out += Piece.Cubic(first, second, to)
        cubic = second
        at = to
    }

    private fun bend(by: Spot, to: Spot) {
        out += Piece.Quad(by, to)
        quad = by
        at = to
    }

    /** An elliptical arc as cubics of a quarter turn at most (SVG 1.1, F.6). */
    private fun arc(wide: Double, tall: Double, tilt: Double, large: Boolean, sweep: Boolean, to: Spot) {
        var (rx, ry) = abs(wide) to abs(tall)
        if (at == to) return
        if (rx == 0.0 || ry == 0.0) return line(to)
        val turn = tilt * PI / 180
        val (dx, dy) = (at.x - to.x) / 2 to (at.y - to.y) / 2
        val x = cos(turn) * dx + sin(turn) * dy
        val y = -sin(turn) * dx + cos(turn) * dy
        // Radii too small to reach grow until they do.
        val reach = (x * x) / (rx * rx) + (y * y) / (ry * ry)
        if (reach > 1) {
            rx *= sqrt(reach)
            ry *= sqrt(reach)
        }
        val under = rx * rx * y * y + ry * ry * x * x
        val k = sqrt(((rx * rx * ry * ry - under) / under).coerceAtLeast(0.0)) * if (large == sweep) -1 else 1
        val (cx, cy) = k * rx * y / ry to -k * ry * x / rx
        val centre = Placing.moved((at.x + to.x) / 2, (at.y + to.y) / 2) after Placing.turned(tilt)

        fun angle(ux: Double, uy: Double, vx: Double, vy: Double): Double {
            val cosine = (ux * vx + uy * vy) / (hypot(ux, uy) * hypot(vx, vy))
            return acos(cosine.coerceIn(-1.0, 1.0)) * if (ux * vy - uy * vx < 0) -1 else 1
        }
        val from = angle(1.0, 0.0, (x - cx) / rx, (y - cy) / ry)
        var span = angle((x - cx) / rx, (y - cy) / ry, (-x - cx) / rx, (-y - cy) / ry)
        if (sweep && span < 0) span += 2 * PI
        if (!sweep && span > 0) span -= 2 * PI

        val parts = ceil(abs(span) / (PI / 2) - 1e-9).toInt().coerceAtLeast(1)
        val each = span / parts
        val lean = 4.0 / 3.0 * tan(each / 4)
        fun spot(px: Double, py: Double) = Spot(
            centre.a * (cx + rx * px) + centre.c * (cy + ry * py) + centre.e,
            centre.b * (cx + rx * px) + centre.d * (cy + ry * py) + centre.f,
        )
        repeat(parts) { n ->
            val (a, b) = from + n * each to from + (n + 1) * each
            val end = if (n == parts - 1) to else spot(cos(b), sin(b))
            out += Piece.Cubic(spot(cos(a) - lean * sin(a), sin(a) + lean * cos(a)), spot(cos(b) + lean * sin(b), sin(b) - lean * cos(b)), end)
        }
        at = to
    }
}
