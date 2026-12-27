package dev.usetroupe.android.core.cards.forms

/**
 * A field's `pattern`, found in a text without going back over it. The platforms' own expressions
 * try every way a text could match, and a pattern an agent wrote can make that take for ever.
 *
 * It knows what such patterns use: classes, groups, choices, counts and anchors.
 */
internal class Pattern private constructor(private val steps: List<Step>) {
    private sealed interface Step {
        class One(val set: Set) : Step

        class Either(val first: Int, val second: Int) : Step

        class Go(val to: Int) : Step

        class At(val holds: (before: Int?, after: Int?) -> Boolean) : Step

        data object Found : Step
    }

    /** Some characters, or all but them. */
    private class Set(val ranges: List<IntRange>, val not: Boolean) {
        operator fun contains(c: Int): Boolean = ranges.any { c in it } != not
    }

    /** Whether some part of [text] matches. A text that is too long to look through does. */
    fun isIn(text: String): Boolean {
        if (text.length.toLong() * steps.size > MOST_WORK) return true
        val codes = codesOf(text)
        var here = ArrayList<Int>()
        val seen = IntArray(steps.size) { -1 }
        val open = ArrayList<Int>()
        for (at in 0..codes.size) {
            val before = codes.getOrNull(at - 1)
            val after = codes.getOrNull(at)
            // It may start at any place.
            here += 0
            val next = ArrayList<Int>()
            for (start in here) {
                open += start
                while (open.isNotEmpty()) {
                    val place = open.removeAt(open.lastIndex)
                    if (seen[place] == at) continue
                    seen[place] = at
                    when (val step = steps[place]) {
                        Step.Found -> return true
                        is Step.One -> if (after != null && after in step.set) next += place + 1
                        is Step.Go -> open += step.to
                        is Step.Either -> {
                            open += step.first
                            open += step.second
                        }
                        is Step.At -> if (step.holds(before, after)) open += place + 1
                    }
                }
            }
            here = next
        }
        return false
    }

    private sealed interface Part {
        class One(val set: Set) : Part

        class At(val holds: (before: Int?, after: Int?) -> Boolean) : Part

        class All(val parts: List<Part>) : Part

        class Any(val parts: List<Part>) : Part

        class Many(val part: Part, val least: Int, val most: Int?) : Part
    }

    private object Unknown : Exception()

    private class Reader(private val text: List<Int>) {
        private var at = 0
        private var depth = 0

        private fun peek(ahead: Int = 0): Char? = text.getOrNull(at + ahead)?.let { if (it <= 0xFFFF) it.toChar() else '\uFFFF' }

        private fun eat(c: Char): Boolean = (peek() == c).also { if (it) at++ }

        fun whole(): Part = choice().also { if (at < text.size) throw Unknown }

        private fun choice(): Part {
            if (++depth > MOST_NESTED) throw Unknown
            val parts = arrayListOf(row())
            while (eat('|')) parts += row()
            depth--
            return if (parts.size == 1) parts[0] else Part.Any(parts)
        }

        private fun row(): Part {
            val parts = ArrayList<Part>()
            while (at < text.size && peek() != '|' && peek() != ')') parts += counted(one())
            return Part.All(parts)
        }

        private fun counted(part: Part): Part {
            var out = part
            while (true) {
                out = when {
                    eat('*') -> Part.Many(out, 0, null)
                    eat('+') -> Part.Many(out, 1, null)
                    eat('?') -> Part.Many(out, 0, 1)
                    eat('{') -> {
                        val least = count() ?: throw Unknown
                        val most = if (eat(',')) count() else least
                        if (!eat('}') || (most != null && most < least)) throw Unknown
                        Part.Many(out, least, most)
                    }
                    else -> return out
                }
                // A lazy one finds the same.
                eat('?')
            }
        }

        private fun count(): Int? {
            val start = at
            var n = 0
            while (peek()?.let { it in '0'..'9' } == true) n = (n * 10 + (text[at++] - '0'.code)).coerceAtMost(MOST_STEPS)
            return if (at == start) null else n
        }

        private fun one(): Part {
            val code = text[at++]
            return when (code.toChar().takeIf { code <= 0xFFFF }) {
                '^' -> Part.At { before, _ -> before == null }
                '$' -> Part.At { _, after -> after == null }
                '.' -> Part.One(Set(listOf('\n'.code..'\n'.code), not = true))
                '[' -> Part.One(set())
                '(' -> {
                    if (eat('?') && !eat(':')) throw Unknown
                    choice().also { if (!eat(')')) throw Unknown }
                }
                '\\' -> when (peek()) {
                    'b' -> edge(true)
                    'B' -> edge(false)
                    else -> Part.One(escaped())
                }
                '*', '+', '?', '{' -> throw Unknown
                else -> Part.One(only(code))
            }
        }

        private fun edge(is_: Boolean): Part {
            at++
            fun word(c: Int?) = c != null && c in WORD
            return Part.At { before, after -> (word(before) != word(after)) == is_ }
        }

        private fun escaped(): Set {
            val code = text.getOrNull(at++) ?: throw Unknown
            return when (val c = if (code <= 0xFFFF) code.toChar() else throw Unknown) {
                'd', 'D' -> Set(DIGIT.ranges, not = c == 'D')
                'w', 'W' -> Set(WORD.ranges, not = c == 'W')
                's', 'S' -> Set(SPACE.ranges, not = c == 'S')
                'n' -> only('\n'.code)
                'r' -> only('\r'.code)
                't' -> only('\t'.code)
                'f' -> only(0x0C)
                'v' -> only(0x0B)
                'x' -> only(hex(2))
                'u' -> only(hex(4))
                in 'a'..'z', in 'A'..'Z', in '0'..'9', '<', '>' -> throw Unknown
                else -> only(code)
            }
        }

        private fun hex(length: Int): Int {
            var n = 0
            repeat(length) { n = n * 16 + (peek()?.digitToIntOrNull(16) ?: throw Unknown).also { at++ } }
            return n
        }

        private fun set(): Set {
            val not = eat('^')
            val ranges = ArrayList<IntRange>()
            var first = true
            while (first || peek() != ']') {
                if (at >= text.size || (peek() == '[' && peek(1) == ':')) throw Unknown
                first = false
                val from = member()
                val range = from.ranges.singleOrNull()?.takeIf { !from.not && it.first == it.last }
                if (range != null && peek() == '-' && peek(1) != null && peek(1) != ']') {
                    at++
                    val to = member().takeUnless { it.not }?.ranges?.singleOrNull()?.takeIf { it.first == it.last } ?: throw Unknown
                    if (to.first < range.first) throw Unknown
                    ranges += range.first..to.first
                } else {
                    ranges += if (from.not) others(from.ranges) else from.ranges
                }
            }
            at++
            return Set(ranges, not)
        }

        private fun member(): Set = if (eat('\\')) escaped() else only(text[at++])

        /** Every character outside [ranges], which are in order. */
        private fun others(ranges: List<IntRange>): List<IntRange> {
            var from = 0
            return ranges.map { range -> (from until range.first).also { from = range.last + 1 } } + listOf(from..0x10FFFF)
        }
    }

    /** Writes the parts out as steps. Counts inside counts can ask for very many. */
    private class Writer {
        val steps = ArrayList<Step>()
        private var parts = 0

        /** Keeps a place for a step that is known later. */
        private fun later(): Int = steps.size.also { steps += Step.Found }

        fun write(part: Part) {
            if (++parts > MOST_STEPS) throw Unknown
            when (part) {
                is Part.One -> steps += Step.One(part.set)
                is Part.At -> steps += Step.At(part.holds)
                is Part.All -> part.parts.forEach(::write)
                is Part.Any -> {
                    val ends = part.parts.dropLast(1).map { each ->
                        val fork = later()
                        write(each)
                        later().also { steps[fork] = Step.Either(fork + 1, steps.size) }
                    }
                    write(part.parts.last())
                    for (end in ends) steps[end] = Step.Go(steps.size)
                }
                is Part.Many -> {
                    repeat(part.least) { write(part.part) }
                    if (part.most == null) {
                        val fork = later()
                        write(part.part)
                        steps += Step.Go(fork)
                        steps[fork] = Step.Either(fork + 1, steps.size)
                    } else {
                        val forks = List(part.most - part.least) { later().also { write(part.part) } }
                        for (fork in forks) steps[fork] = Step.Either(fork + 1, steps.size)
                    }
                }
            }
        }
    }

    companion object {
        private const val MOST_NESTED = 50
        private const val MOST_STEPS = 5_000
        private const val MOST_WORK = 20_000_000L

        private val DIGIT = Set(listOf('0'.code..'9'.code), not = false)
        private val WORD = Set(listOf('0'.code..'9'.code, 'A'.code..'Z'.code, '_'.code..'_'.code, 'a'.code..'z'.code), not = false)
        private val SPACE = Set(listOf(0x09..0x0D, 0x20..0x20), not = false)

        private fun only(code: Int) = Set(listOf(code..code), not = false)

        /** Reads [text], or gives null for one it does not know, which then holds nobody up. */
        fun of(text: String): Pattern? = try {
            Pattern(Writer().apply { write(Reader(codesOf(text)).whole()) }.steps + Step.Found)
        } catch (_: Unknown) {
            null
        }

        private fun codesOf(text: String): List<Int> {
            val out = ArrayList<Int>(text.length)
            var at = 0
            while (at < text.length) {
                val c = text[at++]
                val low = text.getOrNull(at)
                if (c.isHighSurrogate() && low != null && low.isLowSurrogate()) {
                    at++
                    out += 0x10000 + ((c.code - 0xD800) shl 10) + (low.code - 0xDC00)
                } else {
                    out += c.code
                }
            }
            return out
        }
    }
}
