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
    val words = StringBuilder()
}

/** The words between two tags, as a tag of its own inside a `text` or `tspan`. */
internal const val WORDS = "#words"

/** The tree of an SVG file, or null when it is none, is broken, or is over [MOST_CHARS], [MOST_TAGS] or [MAX_DEPTH]. */
internal fun readTree(svg: String): SvgTag? {
    if (svg.length > MOST_CHARS || svg.contains("<!ENTITY", ignoreCase = true)) return null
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
    private var tags = 0

    override fun parser(parser: NSXMLParser, didStartElement: String, namespaceURI: String?, qualifiedName: String?, attributes: Map<Any?, *>) {
        val tag = SvgTag(didStartElement, attributes.entries.associate { it.key.toString() to it.value.toString() })
        if (open.isEmpty()) root = tag else open.last().children += tag
        open.addLast(tag)
        if (++tags > MOST_TAGS || open.size > MAX_DEPTH) parser.abortParsing()
    }

    override fun parser(parser: NSXMLParser, didEndElement: String, namespaceURI: String?, qualifiedName: String?) {
        open.removeLast()
    }

    override fun parser(parser: NSXMLParser, foundCharacters: String) = keep(parser, foundCharacters)

    override fun parser(parser: NSXMLParser, foundCDATA: NSData) = keep(parser, foundCDATA.toByteArray().decodeToString())

    private fun keep(parser: NSXMLParser, text: String) {
        val tag = open.lastOrNull() ?: return
        when {
            tag.name == "style" -> tag.words.append(text)
            open.any { it.name == "text" } -> {
                tag.children += SvgTag(WORDS, emptyMap()).also { it.words.append(text) }
                if (++tags > MOST_TAGS) parser.abortParsing()
            }
        }
    }
}

internal fun SvgTag.all(): Sequence<SvgTag> = sequence {
    yield(this@all)
    children.forEach { yieldAll(it.all()) }
}

/** `24` or `24px`; null for a part of something else. */
private fun SvgTag.pixels(name: String): Float? = attributes[name]?.trim()?.removeSuffix("px")?.toFloatOrNull()?.takeIf { it > 0f }

internal fun SvgTag.viewBox(): String? =
    attributes["viewBox"] ?: pixels("width")?.let { width -> pixels("height")?.let { "0 0 $width $it" } }

/** Width over height as the file gives them, below zero when it does not. */
internal fun SvgTag.ratio(): Float {
    val width = pixels("width")
    val height = pixels("height")
    if (width != null && height != null) return width / height
    val box = attributes["viewBox"]?.trim()?.split(Regex("[\\s,]+"))?.mapNotNull { it.toFloatOrNull() }
    return if (box?.size == 4 && box[3] > 0f) box[2] / box[3] else -1f
}
