package dev.usetroupe.android.core.design

import platform.Foundation.NSData
import platform.Foundation.NSString
import platform.Foundation.NSUTF8StringEncoding
import platform.Foundation.NSXMLParser
import platform.Foundation.NSXMLParserDelegateProtocol
import platform.Foundation.dataUsingEncoding
import platform.darwin.NSObject

/** One tag of an SVG. [words] is the text of a `style` tag, or of [WORDS]. */
internal class SvgTag(val name: String, val attributes: Map<String, String>) {
    val children = mutableListOf<SvgTag>()
    var words = ""
}

/** Deeper than any drawing. All that walks the tree calls itself, and the thread it runs on has a small stack. */
private const val MAX_DEPTH = 64

/** The tree of an SVG file, or null when it is none, is broken, or is deeper than [MAX_DEPTH]. */
internal fun readTree(svg: String): SvgTag? {
    @Suppress("CAST_NEVER_SUCCEEDS")
    val data: NSData = (svg as NSString).dataUsingEncoding(NSUTF8StringEncoding) ?: return null
    val reader = TreeReader()
    val parser = NSXMLParser(data)
    parser.shouldProcessNamespaces = true
    parser.delegate = reader
    return if (parser.parse()) reader.root?.takeIf { it.name == "svg" } else null
}

private class TreeReader : NSObject(), NSXMLParserDelegateProtocol {
    var root: SvgTag? = null
        private set
    private val open = ArrayDeque<SvgTag>()

    override fun parser(parser: NSXMLParser, didStartElement: String, namespaceURI: String?, qualifiedName: String?, attributes: Map<Any?, *>) {
        val tag = SvgTag(didStartElement, attributes.entries.associate { it.key.toString() to it.value.toString() })
        if (open.isEmpty()) root = tag else open.last().children += tag
        open.addLast(tag)
        if (open.size > MAX_DEPTH) parser.abortParsing()
    }

    override fun parser(parser: NSXMLParser, didEndElement: String, namespaceURI: String?, qualifiedName: String?) {
        open.removeLast()
    }

    override fun parser(parser: NSXMLParser, foundCharacters: String) = keep(foundCharacters)

    override fun parser(parser: NSXMLParser, foundCDATA: NSData) = keep(foundCDATA.toByteArray().decodeToString())

    private fun keep(text: String) {
        val tag = open.lastOrNull() ?: return
        when {
            tag.name == "style" -> tag.words += text
            open.any { it.name == "text" } -> tag.children += SvgTag(WORDS, emptyMap()).also { it.words = text }
        }
    }
}

internal fun SvgTag.all(): Sequence<SvgTag> = sequence {
    yield(this@all)
    children.forEach { yieldAll(it.all()) }
}

/** `24` or `24px`; null for a part of something else. */
private fun SvgTag.pixels(name: String): Float? = attributes[name]?.trim()?.removeSuffix("px")?.toFloatOrNull()?.takeIf { it > 0f }

private fun SvgTag.viewBox(): String? =
    attributes["viewBox"] ?: pixels("width")?.let { width -> pixels("height")?.let { "0 0 $width $it" } }

/** Width over height as the file gives them, below zero when it does not. */
internal fun SvgTag.ratio(): Float {
    val width = pixels("width")
    val height = pixels("height")
    if (width != null && height != null) return width / height
    val box = attributes["viewBox"]?.trim()?.split(Regex("[\\s,]+"))?.mapNotNull { it.toFloatOrNull() }
    return if (box?.size == 4 && box[3] > 0f) box[2] / box[3] else -1f
}

/**
 * The file as Skia draws it, or null when its work has no end. Skia knows no style sheet, no words, no `symbol`
 * and no plain `href`: each tag gets what the sheet says as attributes, words become the outlines of their
 * letters, a symbol becomes a drawing inside the `defs`, and an `href` the older `xlink:href`. The root fills the room it gets.
 */
internal fun skiaSvg(root: SvgTag): String? {
    val styled = SvgSheet(root).applied() ?: return null
    if (!styled.ends()) return null
    return buildString {
        val room = mapOf("xmlns" to "http://www.w3.org/2000/svg", "xmlns:xlink" to "http://www.w3.org/1999/xlink", "width" to "100%", "height" to "100%")
        write(styled, Lettering().inside(styled), styled.attributes + room + listOfNotNull(styled.viewBox()?.let { "viewBox" to it }))
    }
}

private val LEFT_OUT = NOT_SHAPES + setOf("style", "title", "desc", "metadata")

private fun StringBuilder.write(tag: SvgTag, lettering: Lettering, attributes: Map<String, String>) {
    val name = when (tag.name) {
        "a", "switch", "text" -> "g"
        "symbol" -> "svg"
        else -> tag.name
    }
    if (tag.name == "symbol") append("<defs>")
    append('<').append(name)
    attributes.forEach { (key, value) ->
        val known = if (key == "href") "xlink:href" else key
        if (ATTRIBUTE.matches(known)) append(' ').append(known).append("=\"").append(escaped(value)).append('"')
    }
    append('>')
    val children = if (tag.name == "text") writtenOut(tag, lettering) else tag.children
    children.forEach { if (it.name !in LEFT_OUT) write(it, lettering.inside(it), if (it.name == "text") it.attributes - PLACES else it.attributes) }
    append("</").append(name).append('>')
    if (tag.name == "symbol") append("</defs>")
}

private val ATTRIBUTE = Regex("[A-Za-z][A-Za-z0-9-]*|xmlns:xlink|xlink:href")

private fun escaped(value: String) = value.replace("&", "&amp;").replace("<", "&lt;").replace("\"", "&quot;")

/** More than any icon asks for, and still drawn at once. */
private const val MOST_WORK = 200_000L

/**
 * Whether drawing this comes to an end soon. A copy, a clip or a mask is drawn again for each tag that names it,
 * and a pattern for each shape under the one that names it, so a few tags can ask for billions of steps, or for
 * themselves, which would overflow the stack.
 */
private fun SvgTag.ends(): Boolean {
    val named = all().mapNotNull { tag -> tag.attributes["id"]?.let { it to tag } }.toMap()
    val done = HashMap<SvgTag, Long>()
    val open = LinkedHashSet<SvgTag>()

    /** How much there is to draw, or null when it is too much. */
    fun work(tag: SvgTag): Long? {
        done[tag]?.let { return it }
        if (open.size > MAX_DEPTH || !open.add(tag)) return null
        var shapes = 1L + tag.words.length
        for (child in tag.children) shapes += work(child) ?: return null
        var paint = 1L
        for ((key, value) in tag.attributes) {
            val target = REFERENCE.find(value)?.let { named[it.groupValues[1]] } ?: continue
            val cost = work(target) ?: return null
            if (key == "fill" || key == "stroke") paint += cost else shapes += cost
        }
        open.remove(tag)
        return (shapes * paint).takeIf { it <= MOST_WORK }?.also { done[tag] = it }
    }
    return work(this) != null
}

private val REFERENCE = Regex("""^\s*(?:url\(\s*['"]?)?#([^'")\s]+)""")
