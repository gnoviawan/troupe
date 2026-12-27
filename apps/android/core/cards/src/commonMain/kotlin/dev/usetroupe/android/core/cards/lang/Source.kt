package dev.usetroupe.android.core.cards.lang

// Preparing a program's text (spec 1.2): out of its markdown fences, without comments, and with
// what a reply that is still arriving left open closed (4, rule 2). Read by hand rather than with
// regular expressions, since those can run out of stack or time on a hostile text.

private fun isSpace(c: Char): Boolean = c == ' ' || c in '\t'..'\r'

/** Where the text after leading white space starts, from [from]. */
private fun skipSpace(text: String, from: Int): Int {
    var i = from
    while (i < text.length && isSpace(text[i])) i++
    return i
}

/** Whether [text] starts with `name =` or `$name =`, and not `==`. */
internal fun startsStatement(text: String, from: Int = 0): Boolean {
    var i = skipSpace(text, from)
    if (i < text.length && text[i] == '$') i++
    if (i >= text.length || !isWord(text[i]) || text[i] in '0'..'9') return false
    while (i < text.length && isWord(text[i])) i++
    i = skipSpace(text, i)
    return i < text.length && text[i] == '=' && (i + 1 == text.length || text[i + 1] != '=')
}

/** Whether a block's first line that is not a comment starts a statement. */
private fun startsProgram(block: String): Boolean {
    var at = 0
    while (true) {
        val i = skipSpace(block, at)
        if (!block.startsWith("//", i) && !block.startsWith("#", i)) return startsStatement(block, at)
        val end = block.indexOf('\n', i)
        if (end < 0) return startsStatement(block, at)
        at = end + 1
    }
}

private class Fence(val tag: String, val rest: String)

/** A line that starts with three backticks: its tag and what follows. */
private fun fenceOf(line: String): Fence? {
    fun skip(from: Int, more: (Char) -> Boolean): Int {
        var i = from
        while (i < line.length && more(line[i])) i++
        return i
    }
    val blank = { c: Char -> c == ' ' || c == '\t' }
    val ticks = skip(0, blank)
    if (!line.startsWith("```", ticks)) return null
    val start = skip(ticks + 3, blank)
    val end = skip(start) { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it in "_.+-" }
    return Fence(line.substring(start, end), line.substring(end).removeSuffix("\r").trim(' ', '\t'))
}

/** Code on the line that opens a fence: "```openui root = …" or "```root = …". */
private fun openerCode(fence: Fence): String? = when {
    startsStatement(fence.rest) -> fence.rest
    fence.tag.isNotEmpty() && fence.rest.startsWith("=") && !fence.rest.startsWith("==") -> "${fence.tag} ${fence.rest}"
    else -> null
}

/** Whether a string or a bracket is open after the lines so far. */
private class Scan {
    var open = false
    var depth = 0

    fun read(line: String) {
        var i = 0
        while (i < line.length) {
            val c = line[i]
            when {
                open -> if (c == '\\') i++ else if (c == '"') open = false
                c == '"' -> open = true
                c == '(' || c == '[' || c == '{' -> depth++
                (c == ')' || c == ']' || c == '}') && depth > 0 -> depth--
            }
            i++
        }
    }
}

/** The program out of markdown fences, or [input] when no fence holds one. */
internal fun stripFences(input: String): String {
    if ("```" !in input) return input
    val blocks = ArrayList<String>()
    val outside = ArrayList<String>()
    var body: ArrayList<String>? = null
    // A script beside the program is not part of it.
    var script = false
    val scan = Scan()
    for (line in input.split('\n')) {
        val fence = if (scan.open) null else fenceOf(line)
        if (fence == null) {
            if (script) continue
            (body ?: outside).add(line)
            if (scan.open || scan.depth > 0 || body != null || startsStatement(line)) scan.read(line)
            continue
        }
        scan.depth = 0
        val lines = body
        if (lines != null) {
            if (!script) blocks += lines.joinToString("\n")
            body = null
            script = false
            continue
        }
        // Three backticks that close on the same line are inline code.
        if ("```" in fence.rest) continue
        script = fence.tag.equals("openui-js", ignoreCase = true)
        body = ArrayList<String>().apply { openerCode(fence)?.let { add(it) } }
    }
    body?.let { if (!script) blocks += it.joinToString("\n") }
    return when {
        blocks.any(::startsProgram) -> blocks.joinToString("\n")
        outside.any { startsStatement(it) } || blocks.all { jsTrim(it).isEmpty() } -> outside.joinToString("\n")
        else -> blocks.joinToString("\n")
    }
}

/** [input] without `//` and `#` comments. A string may go over several lines. */
internal fun stripComments(input: String): String {
    var quote: Char? = null
    return input.split('\n').joinToString("\n") { line ->
        var i = 0
        while (i < line.length) {
            val c = line[i]
            when {
                quote != null -> if (c == '\\') i++ else if (c == quote) quote = null
                c == '"' || c == '\'' -> quote = c
                c == '#' || (c == '/' && i + 1 < line.length && line[i + 1] == '/') ->
                    return@joinToString line.substring(0, i).trimEnd(::isJsSpace)
            }
            i++
        }
        line
    }
}

internal fun prepare(input: String): String = jsTrim(stripComments(stripFences(jsTrim(input))))

/** [text] with its open string and brackets closed, and whether anything was open. */
internal class Closed(val text: String, val incomplete: Boolean)

internal fun autoClose(input: String): Closed {
    val open = ArrayDeque<Char>()
    var quote: Char? = null
    var escaped = false
    for (c in input) {
        when {
            escaped -> escaped = false
            quote != null -> if (c == '\\') escaped = true else if (c == quote) quote = null
            c == '"' || c == '\'' -> quote = c
            c == '(' -> open += ')'
            c == '[' -> open += ']'
            c == '{' -> open += '}'
            open.isNotEmpty() && c == open.last() -> open.removeLast()
        }
    }
    if (quote == null && open.isEmpty()) return Closed(input, incomplete = false)
    val out = StringBuilder(input)
    quote?.let {
        if (escaped) out.append('\\')
        out.append(it)
    }
    while (open.isNotEmpty()) out.append(open.removeLast())
    return Closed(out.toString(), incomplete = true)
}
