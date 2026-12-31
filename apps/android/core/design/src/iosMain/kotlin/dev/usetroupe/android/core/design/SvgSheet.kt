package dev.usetroupe.android.core.design

/**
 * The style sheets of an SVG. It reads what drawing programs write: rules for a tag, a class or an id, also
 * inside or right under another. Any other rule is left out, as a browser leaves out one it cannot read.
 */
internal class SvgSheet(private val root: SvgTag) {
    private class Step(val tag: String?, val id: String?, val classes: List<String>, val rightUnder: Boolean) {
        fun fits(element: SvgTag, elementClasses: List<String>) =
            (tag == null || tag == element.name) && (id == null || id == element.attributes["id"]) && elementClasses.containsAll(classes)
    }

    /** Its steps stand from [first] to [last] in [steps]. */
    private class Rule(val first: Int, val last: Int, val weight: Int, val says: Map<String, String>)

    private val steps = mutableListOf<Step>()
    private val rules = mutableListOf<Rule>()

    init {
        root.all().filter { it.name == "style" }.forEach { read(it.words.replace(COMMENT, " "), nested = 0) }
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
            val (tag, marks) = COMPOUND.matchEntire(word)?.destructured ?: return
            val names = MARK.findAll(marks).map { it.value }.toList()
            val id = names.lastOrNull { it.startsWith('#') }?.drop(1)
            val classes = names.filter { it.startsWith('.') }.map { it.drop(1) }
            read += Step(tag.takeIf { it.isNotEmpty() && it != "*" }, id, classes, rightUnder)
            weight += (if (id != null) 10_000 else 0) + classes.size * 100 + (if (read.last().tag != null) 1 else 0)
            rightUnder = false
        }
        if (read.isEmpty()) return
        rules += Rule(steps.size, steps.size + read.lastIndex, weight, says)
        steps += read
    }

    /** The tree with each rule, and each `style`, written out as attributes; null when that is too much work. */
    fun applied(): SvgTag? {
        if (root.all().count().toLong() * steps.size > MOST_TRIES) return null
        val none = BooleanArray(steps.size)
        val starts = BooleanArray(steps.size).also { rules.forEach { rule -> it[rule.first] = true } }
        return apply(root, none, none, starts)
    }

    /** One look at each step for each tag: [parent] says which steps ended at the tag above, [above] at any of those above. */
    private fun apply(tag: SvgTag, parent: BooleanArray, above: BooleanArray, starts: BooleanArray): SvgTag {
        val classes = tag.attributes["class"]?.split(SPACE).orEmpty()
        val here = BooleanArray(steps.size) { i ->
            steps[i].fits(tag, classes) && (starts[i] || if (steps[i].rightUnder) parent[i - 1] else above[i - 1])
        }
        val said = LinkedHashMap(tag.attributes)
        rules.filter { here[it.last] }.sortedBy { it.weight }.forEach { said += it.says }
        tag.attributes["style"]?.let { said += declarations(it) }
        said.remove("style")
        said.remove("class")
        val upTo = BooleanArray(steps.size) { above[it] || here[it] }
        return SvgTag(tag.name, said).also { copy ->
            copy.words = tag.words
            tag.children.mapTo(copy.children) { apply(it, here, upTo, starts) }
        }
    }

    private companion object {
        val COMMENT = Regex("""/\*[\s\S]*?\*/""")
        val SPACE = Regex("""\s+""")
        val COMPOUND = Regex("""([A-Za-z][\w-]*|\*)?((?:[.#][\w-]+)*)""")
        val MARK = Regex("""[.#][\w-]+""")
        val SHOWN = setOf("", "all", "screen")
        const val MOST_TRIES = 2_000_000L

        fun declarations(css: String): Map<String, String> = css.split(';').mapNotNull { one ->
            val name = one.substringBefore(':', "").trim()
            val value = one.substringAfter(':', "").substringBefore('!').trim()
            if (name.isEmpty() || value.isEmpty()) null else name to value
        }.toMap()
    }
}
