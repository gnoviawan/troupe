package dev.usetroupe.android.core.design

/**
 * The style sheets of an SVG. It reads what drawing programs write: rules for a tag, a class or an id, also
 * inside or right under another. Any other rule is left out, as a browser leaves out one it cannot read.
 */
internal class SvgSheet(private val root: SvgTag, private val meter: SvgMeter) {
    private class Step(val tag: String?, val id: String?, val classes: List<String>, val rightUnder: Boolean) {
        fun fits(element: SvgTag, elementClasses: Set<String>) =
            (tag == null || tag == element.name) && (id == null || id == element.attributes["id"]) && elementClasses.containsAll(classes)
    }

    /** Its steps stand from [first] to [last] in [steps]. */
    private class Rule(val first: Int, val last: Int, val weight: Int, val says: Map<String, String>)

    private val steps = mutableListOf<Step>()
    private val rules = mutableListOf<Rule>()

    init {
        val sheets = root.all().filter { it.name == "style" }.toList()
        if (sheets.sumOf { it.words.length } > MOST_CSS) throw TooMuch()
        sheets.forEach { read(withoutComments(it.words.toString()), nested = 0) }
    }

    private fun read(css: String, nested: Int) {
        var from = 0
        while (true) {
            val open = css.indexOf('{', from)
            if (open < 0 || nested > 2) return
            val close = closeOf(css, open)
            val head = css.substring(from, open).substringAfterLast(';').trim()
            val body = css.substring(open + 1, close)
            when {
                head.startsWith("@media") -> if (head.removePrefix("@media").trim().lowercase() in SHOWN) read(body, nested + 1)
                !head.startsWith("@") -> declarations(body).let { says -> head.split(',').forEach { add(it, says) } }
            }
            from = close + 1
        }
    }

    private fun closeOf(css: String, open: Int): Int {
        var depth = 0
        for (i in open until css.length) {
            if (css[i] == '{') depth++
            if (css[i] == '}' && --depth == 0) return i
        }
        return css.length
    }

    private fun add(selector: String, says: Map<String, String>) {
        val read = mutableListOf<Step>()
        var weight = 0
        var rightUnder = false
        for (word in selector.replace(">", " > ").split(SPACE).filter { it.isNotEmpty() }) {
            if (word == ">") {
                rightUnder = true
                continue
            }
            val step = stepOf(word, rightUnder) ?: return
            read += step
            weight += (if (step.id != null) 10_000 else 0) + step.classes.size * 100 + (if (step.tag != null) 1 else 0)
            rightUnder = false
        }
        if (read.isEmpty()) return
        if (steps.size + read.size > MOST_STEPS) throw TooMuch()
        rules += Rule(steps.size, steps.size + read.lastIndex, weight, says)
        steps += read
    }

    /**
     * `rect`, `.a`, `path.a.b#c` or `*`; null for any other. A loop and no pattern: Kotlin/Native calls itself
     * for each round of a repeated group, and a few thousand classes in a row would overflow the stack.
     */
    private fun stepOf(word: String, rightUnder: Boolean): Step? {
        var at = word.indexOfFirst { it == '.' || it == '#' }.let { if (it < 0) word.length else it }
        val tag = word.substring(0, at)
        if (tag.isNotEmpty() && tag != "*" && !(tag[0] in 'a'..'z' || tag[0] in 'A'..'Z')) return null
        if (tag != "*" && !tag.all(::inName)) return null
        var id: String? = null
        val classes = mutableListOf<String>()
        while (at < word.length) {
            val mark = word[at]
            val from = at + 1
            at = from
            while (at < word.length && inName(word[at])) at++
            if (at == from || (mark != '.' && mark != '#')) return null
            val name = word.substring(from, at)
            if (mark == '#') id = name else classes += name
        }
        return Step(tag.takeIf { it.isNotEmpty() && it != "*" }, id, classes, rightUnder)
    }

    /** The tree with each rule, and each `style`, written out as attributes, and of those only what is [KNOWN]. */
    fun applied(): SvgTag {
        val none = BooleanArray(steps.size)
        val starts = BooleanArray(steps.size).also { rules.forEach { rule -> it[rule.first] = true } }
        return apply(root, none, none, starts)
    }

    /** What it takes to hold every step against one tag. */
    private val looks by lazy { 1 + steps.sumOf { 1 + it.classes.size } }

    /** One look at each step for each tag: [parent] says which steps ended at the tag above, [above] at any of those above. */
    private fun apply(tag: SvgTag, parent: BooleanArray, above: BooleanArray, starts: BooleanArray): SvgTag {
        meter.spend(looks)
        val classes = tag.attributes["class"]?.split(SPACE).orEmpty().toSet()
        val here = BooleanArray(steps.size) { i ->
            steps[i].fits(tag, classes) && (starts[i] || if (steps[i].rightUnder) parent[i - 1] else above[i - 1])
        }
        val said = LinkedHashMap(tag.attributes.filterKeys { it in KNOWN })
        for (rule in rules.filter { here[it.last] }.sortedBy { it.weight }) {
            meter.spend(rule.says.size)
            said += rule.says
        }
        tag.attributes["style"]?.let { said += declarations(it) }
        said.remove("style")
        said.remove("class")
        if (said.values.any { it.length > MOST_VALUE }) throw TooMuch()
        val upTo = BooleanArray(steps.size) { above[it] || here[it] }
        return SvgTag(tag.name, said).also { copy ->
            copy.words.append(tag.words)
            tag.children.mapTo(copy.children) { apply(it, here, upTo, starts) }
        }
    }

    private companion object {
        val SPACE = Regex("""\s+""")
        val SHOWN = setOf("", "all", "screen")
        const val MOST_CSS = 64 * 1024
        const val MOST_STEPS = 500

        fun inName(char: Char) = char in 'a'..'z' || char in 'A'..'Z' || char in '0'..'9' || char == '-' || char == '_'

        /** One that is never closed goes on to the end. */
        fun withoutComments(css: String): String = buildString {
            var from = 0
            while (true) {
                val open = css.indexOf("/*", from)
                append(css, from, if (open < 0) css.length else open)
                if (open < 0) break
                append(' ')
                val close = css.indexOf("*/", open + 2)
                if (close < 0) break
                from = close + 2
            }
        }

        fun declarations(css: String): Map<String, String> = css.split(';').mapNotNull { one ->
            val name = one.substringBefore(':', "").trim()
            val value = one.substringAfter(':', "").substringBefore('!').trim()
            if (name !in KNOWN || value.isEmpty()) null else name to value
        }.toMap()
    }
}
