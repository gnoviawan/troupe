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

internal val FONT = setOf("font-size", "font-weight", "font-style", "font-family", "text-anchor", "letter-spacing")

/** What `text` takes from the tags around it. */
internal class Lettering(
    private val meter: SvgMeter,
    private val size: Float = 16f,
    private val weight: Int = 400,
    private val slanted: Boolean = false,
    private val families: String = "",
    val anchor: String = "start",
    private val spacing: Float = 0f,
) {
    private val style get() = FontStyle(FontWeight(weight), FontWidth.NORMAL, if (slanted) FontSlant.ITALIC else FontSlant.UPRIGHT)
    private val font by lazy {
        meter.spend(FONT_WORK)
        val names = families.split(',').map { name -> name.trim(' ', '\'', '"').let { GENERIC[it] ?: it } }.filter { it.isNotEmpty() }
        Font((names.take(MOST_FAMILIES) + "Helvetica Neue").firstNotNullOfOrNull { FontMgr.default.matchFamilyStyle(it, style) }, size)
    }

    fun inside(tag: SvgTag): Lettering {
        val says = tag.attributes
        if (says.keys.none { it in FONT }) return this
        val size = says["font-size"]?.let { length(it) } ?: size
        return Lettering(
            meter,
            size,
            says["font-weight"]?.trim()?.let { WEIGHTS[it] ?: it.toIntOrNull()?.coerceIn(1, 1000) } ?: weight,
            says["font-style"]?.let { it.trim() != "normal" } ?: slanted,
            says["font-family"]?.take(MOST_FAMILY_CHARS) ?: families,
            says["text-anchor"]?.trim() ?: anchor,
            says["letter-spacing"]?.let { length(it) } ?: spacing,
        )
    }

    /** `12`, `12px` or `0.35em`; of a list the first. */
    fun length(value: String): Float? {
        val one = value.trim().substringBefore(' ').substringBefore(',')
        return if (one.endsWith("em")) one.removeSuffix("em").toFloatOrNull()?.times(size) else one.removeSuffix("px").toFloatOrNull()
    }

    /** The outlines of [words] from [x] on the line [y], a few letters to a path. Returns where the next word starts. */
    fun write(words: String, x: Float, y: Float, write: ((path: String) -> Unit)?): Float {
        val path = StringBuilder()
        fun flush() {
            meter.spend(path.length * OUTLINE_WORK)
            if (path.isNotEmpty()) write?.invoke(path.toString())
            path.clear()
        }
        var at = x
        var i = 0
        while (i < words.length) {
            meter.spend(LETTER_WORK)
            val pair = words[i].isHighSurrogate() && i + 1 < words.length && words[i + 1].isLowSurrogate()
            val point = if (pair) 0x10000 + ((words[i].code - 0xD800) shl 10) + (words[i + 1].code - 0xDC00) else words[i].code
            i += if (pair) 2 else 1
            val (font, glyph) = glyphOf(point) ?: continue
            if (write != null) font.getPath(glyph)?.forEach { it?.let { segment -> path.write(segment, at, y) } }
            if (path.length > LONG) flush()
            at += font.getWidths(shortArrayOf(glyph)).first() + spacing
        }
        flush()
        return at
    }

    private fun glyphOf(point: Int): Pair<Font, Short>? {
        font.getUTF32Glyph(point).let { if (it != NONE) return font to it }
        val other: Typeface = FontMgr.default.matchFamilyStyleCharacter(null, style, emptyArray(), point) ?: return null
        return Font(other, size).let { it to it.getUTF32Glyph(point) }.takeIf { it.second != NONE }
    }

    private companion object {
        const val NONE: Short = 0

        /** The phone looks through its fonts for a sign that this one has not. Each letter is measured, then written. */
        const val LETTER_WORK = 200

        /** What Skia takes to draw a path grows with the square of its length. */
        const val LONG = 4_000

        /** Less than for a path of the file, which can be a tangle. */
        const val OUTLINE_WORK = 2
        const val FONT_WORK = 2_000
        const val MOST_FAMILIES = 4
        const val MOST_FAMILY_CHARS = 200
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

private class Word(val text: String, val lettering: Lettering, val dx: Float, val dy: Float, val said: Map<String, String>)

/** A `text` as Skia draws it, which knows none: [write] gets each word as the data of a path, with what its `tspan` says. */
internal fun writtenOut(text: SvgTag, around: Lettering, write: (said: Map<String, String>, path: String) -> Unit) {
    val lines = mutableListOf(Line(0f, 0f))
    var space = true
    var dx = 0f
    var dy = 0f

    fun read(tag: SvgTag, lettering: Lettering, said: Map<String, String>) {
        if (tag.name == WORDS) {
            val words = tag.words.toString().replace(SPACE, " ").let { if (space) it.trimStart() else it }
            if (words.isEmpty()) return
            space = words.endsWith(' ')
            lines.last().words += Word(words, lettering, dx, dy, said)
            dx = 0f
            dy = 0f
            return
        }
        val x = tag.attributes["x"]?.let(lettering::length)
        val y = tag.attributes["y"]?.let(lettering::length)
        if (x != null || y != null) lines += Line(x ?: lines.last().x, y ?: lines.last().y)
        tag.attributes["dx"]?.let(lettering::length)?.let { dx += it }
        tag.attributes["dy"]?.let(lettering::length)?.let { dy += it }
        tag.children.forEach { if (it.name in LETTERED) read(it, lettering.inside(it), if (it.name == WORDS) said else said + it.attributes) }
    }
    read(text, around, emptyMap())

    // Down the lines as down the words: a `dy` holds until another place is named.
    for (line in lines) {
        val width = line.words.fold(0f) { at, word -> word.lettering.write(word.text, at + word.dx, 0f, null) }
        var x = when (line.words.firstOrNull()?.lettering?.anchor) {
            "middle" -> line.x - width / 2
            "end" -> line.x - width
            else -> line.x
        }
        var y = line.y
        for (word in line.words) {
            y += word.dy
            x = word.lettering.write(word.text, x + word.dx, y) { path -> write(word.said - PLACES, path) }
        }
    }
}

private val SPACE = Regex("\\s+")
private val LETTERED = setOf(WORDS, "tspan", "a")
