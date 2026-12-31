package dev.usetroupe.android.core.design

import org.jetbrains.skia.Font
import org.jetbrains.skia.FontMgr
import org.jetbrains.skia.FontSlant
import org.jetbrains.skia.FontStyle
import org.jetbrains.skia.FontWeight
import org.jetbrains.skia.FontWidth
import org.jetbrains.skia.PathSegment
import org.jetbrains.skia.PathVerb
import org.jetbrains.skia.Typeface

/** The words between two tags, as a tag of its own inside a `text` or `tspan`. */
internal const val WORDS = "#words"

/** What `text` takes from the tags around it. */
internal class Lettering(
    private val size: Float = 16f,
    private val weight: Int = 400,
    private val slanted: Boolean = false,
    private val families: List<String> = emptyList(),
    val anchor: String = "start",
    private val spacing: Float = 0f,
) {
    private val style get() = FontStyle(FontWeight(weight), FontWidth.NORMAL, if (slanted) FontSlant.ITALIC else FontSlant.UPRIGHT)
    private val font by lazy { Font((families + "Helvetica Neue").firstNotNullOfOrNull { FontMgr.default.matchFamilyStyle(it, style) }, size) }

    fun inside(tag: SvgTag): Lettering {
        val says = tag.attributes
        if (says.keys.none { it in FONT }) return this
        val size = says["font-size"]?.let { length(it) } ?: size
        return Lettering(
            size,
            says["font-weight"]?.trim()?.let { WEIGHTS[it] ?: it.toIntOrNull() } ?: weight,
            says["font-style"]?.let { it.trim() != "normal" } ?: slanted,
            says["font-family"]?.split(',')?.map { name -> name.trim(' ', '\'', '"').let { GENERIC[it] ?: it } } ?: families,
            says["text-anchor"]?.trim() ?: anchor,
            says["letter-spacing"]?.let { length(it) } ?: spacing,
        )
    }

    /** `12`, `12px` or `0.35em`; of a list the first. */
    fun length(value: String): Float? {
        val one = value.trim().split(' ', ',').first()
        return if (one.endsWith("em")) one.removeSuffix("em").toFloatOrNull()?.times(size) else one.removeSuffix("px").toFloatOrNull()
    }

    /** The outlines of [words] from [x] on the line [y], written to [path]. Returns where the next word starts. */
    fun write(words: String, x: Float, y: Float, path: StringBuilder?): Float {
        var at = x
        var i = 0
        while (i < words.length) {
            val pair = words[i].isHighSurrogate() && i + 1 < words.length && words[i + 1].isLowSurrogate()
            val point = if (pair) 0x10000 + ((words[i].code - 0xD800) shl 10) + (words[i + 1].code - 0xDC00) else words[i].code
            i += if (pair) 2 else 1
            val (font, glyph) = glyphOf(point) ?: continue
            if (path != null) font.getPath(glyph)?.forEach { it?.let { segment -> path.write(segment, at, y) } }
            at += font.getWidths(shortArrayOf(glyph)).first() + spacing
        }
        return at
    }

    private fun glyphOf(point: Int): Pair<Font, Short>? {
        font.getUTF32Glyph(point).let { if (it != NONE) return font to it }
        val other: Typeface = FontMgr.default.matchFamilyStyleCharacter(null, style, emptyArray(), point) ?: return null
        return Font(other, size).let { it to it.getUTF32Glyph(point) }.takeIf { it.second != NONE }
    }

    private companion object {
        const val NONE: Short = 0
        val FONT = setOf("font-size", "font-weight", "font-style", "font-family", "text-anchor", "letter-spacing")
        val WEIGHTS = mapOf("normal" to 400, "bold" to 700, "bolder" to 700, "lighter" to 300)
        val GENERIC = mapOf("monospace" to "Menlo", "serif" to "Times New Roman", "sans-serif" to "Helvetica Neue", "system-ui" to "Helvetica Neue")
    }
}

private fun StringBuilder.write(segment: PathSegment, x: Float, y: Float) {
    val (letter, points) = when (segment.verb) {
        PathVerb.MOVE -> 'M' to listOf(segment.p0)
        PathVerb.LINE -> 'L' to listOf(segment.p1)
        // No font has a conic. Without its weight it is a little off.
        PathVerb.QUAD, PathVerb.CONIC -> 'Q' to listOf(segment.p1, segment.p2)
        PathVerb.CUBIC -> 'C' to listOf(segment.p1, segment.p2, segment.p3)
        PathVerb.CLOSE -> 'Z' to emptyList()
        PathVerb.DONE -> return
    }
    append(letter)
    points.filterNotNull().forEach { append(it.x + x).append(' ').append(it.y + y).append(' ') }
}

/** Words that stand together: a new place starts another line, and `text-anchor` moves a line as a whole. */
private class Line(val x: Float, val y: Float) {
    val words = mutableListOf<Word>()
}

private class Word(val text: String, val lettering: Lettering, val dx: Float, val dy: Float, val attributes: Map<String, String>)

/** A `text` as Skia draws it, which knows none: each word as a path, with what its `tspan` says. */
internal fun writtenOut(text: SvgTag, around: Lettering): List<SvgTag> {
    val lines = mutableListOf(Line(0f, 0f))
    var space = true
    var dx = 0f
    var dy = 0f

    fun read(tag: SvgTag, lettering: Lettering, attributes: Map<String, String>) {
        if (tag.name == WORDS) {
            val words = tag.words.replace(Regex("\\s+"), " ").let { if (space) it.trimStart() else it }
            if (words.isEmpty()) return
            space = words.endsWith(' ')
            lines.last().words += Word(words, lettering, dx, dy, attributes)
            dx = 0f
            dy = 0f
            return
        }
        val x = tag.attributes["x"]?.let(lettering::length)
        val y = tag.attributes["y"]?.let(lettering::length)
        if (x != null || y != null) lines += Line(x ?: lines.last().x, y ?: lines.last().y)
        tag.attributes["dx"]?.let(lettering::length)?.let { dx += it }
        tag.attributes["dy"]?.let(lettering::length)?.let { dy += it }
        tag.children.forEach { read(it, lettering.inside(it), if (it.name == WORDS) attributes else attributes + it.attributes) }
    }
    read(text, around, emptyMap())

    // Down the lines as down the words: a `dy` holds until another place is named.
    return lines.flatMap { line ->
        val width = line.words.fold(0f) { at, word -> word.lettering.write(word.text, at + word.dx, 0f, null) }
        var x = when (line.words.firstOrNull()?.lettering?.anchor) {
            "middle" -> line.x - width / 2
            "end" -> line.x - width
            else -> line.x
        }
        var y = line.y
        line.words.map { word ->
            y += word.dy
            val path = StringBuilder()
            x = word.lettering.write(word.text, x + word.dx, y, path)
            SvgTag("path", word.attributes - PLACES + ("d" to path.toString()))
        }
    }
}

/** They place words, and mean something else on a path or nothing at all. */
internal val PLACES = setOf("x", "y", "dx", "dy")
