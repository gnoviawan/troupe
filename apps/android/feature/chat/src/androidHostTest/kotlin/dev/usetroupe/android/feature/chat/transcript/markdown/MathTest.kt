package dev.usetroupe.android.feature.chat.transcript.markdown

import dev.usetroupe.android.core.design.TroupeColors
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MathTest {
    private fun card(source: String) = parseMarkdown(source, options = MarkdownOptions(filePathLinks = false, math = true))

    private fun line(source: String) = (card(source).single() as MdParagraph).inlines

    private fun inline(tex: String) = MdMath(tex, display = false)

    private fun display(tex: String) = MdMath(tex, display = true)

    @Test
    fun `formulas in a line`() {
        assertEquals(listOf(MdText("So "), inline("x^2"), MdText(" and "), inline("a_1 b_1"), MdText(".")), line("So \$x^2\$ and \\(a_1 b_1\\)."))
        assertEquals(listOf(MdStrong(listOf(MdText("rate "), inline("r*s*t")))), line("**rate \$r*s*t\$**"))
        assertEquals(listOf(MdText("("), inline("n"), MdText(")")), line("(\$n\$)"))
    }

    @Test
    fun `money and shell variables stay text`() {
        val texts = listOf(
            "\$0.60", "\$10 to \$20", "costs \$5 and \$6.", "\$HOME/\$USER", "a\$x\$ b", "\$x\$y", "\$ x\$", "\$x \$", "\$\$", "\$\$\$x\$\$\$",
            "costs \$5, or `echo \$x`", "only \\(open", "only \$\$open",
        )
        for (text in texts) assertTrue(text, line(text).none { it is MdMath })
        assertEquals(listOf(MdText("\$x\$ and \$y\$")), line("\\\$x\$ and \\\$y\\\$"))
    }

    @Test
    fun `a formula takes its own lines, whatever they start with`() {
        val formula = MdParagraph(listOf(display("\na\n- b\n+ c\n")))
        assertEquals(listOf(MdParagraph(listOf(MdText("Then"))), formula, MdParagraph(listOf(MdText("done")))), card("Then\n\$\$\na\n- b\n+ c\n\$\$\ndone"))
        assertEquals(listOf(formula), card("\\[\na\n- b\n+ c\n\\]"))
        assertEquals(listOf(MdParagraph(listOf(display("x = 1")))), card("```math\nx = 1\n```"))
    }

    @Test
    fun `code keeps its dollars`() {
        assertEquals(listOf(MdCode("\$x\$")), line("`\$x\$`"))
        assertEquals(listOf(MdCodeBlock("sh", "echo \$a \$b", closed = true)), card("```sh\necho \$a \$b\n```"))
    }

    @Test
    fun `a reply reads no formulas`() {
        assertEquals(listOf(MdParagraph(listOf(MdText("So \$x^2\$ holds")))), parseMarkdown("So \$x^2\$ holds"))
    }

    /** The pairs of Rune's `formulas_tests.rs`. */
    @Test
    fun `commands that a string swallowed come back`() {
        val pairs = listOf(
            "\u000Crac{a}{b}" to """\frac{a}{b}""",
            "a \times b" to """a \times b""",
            "x\\\\\neq y" to "x\\\\\neq y",
            "\theta \\\\ \nu" to "\\theta \\\\ \nu",
            "a\nu b" to "a\nu b",
            "a \nu b" to """a \nu b""",
            "\nabla f" to """\nabla f""",
            "\rho x" to """\rho x""",
            "\\\\\text{a}" to """\\\text{a}""",
            "a\tab" to "a\tab",
            "\beta \neq 1" to """\beta \neq 1""",
            "x\\\\ \right" to "x\\\\ \right",
            "\times\neq" to """\times\neq""",
            "E = mc^2" to "E = mc^2",
        )
        for ((written, meant) in pairs) assertEquals(meant, repairedTex(written))
    }

    @Test
    fun `TalkBack says a formula in words`() {
        assertEquals("fraction: a over b", Formulas.read("""\frac{a}{b}""", display = true)?.spoken)
        val said = buildProse(line("Then \$x^2\$ grows"), TroupeColors.Dark, MarkdownActions()).text.text
        assertEquals("Then x squared grows", said)
    }

    @Test
    fun `what TeX cannot read shows its source`() {
        for (tex in listOf("""\nosuchcommand{x}""", """\frac{a}{""", "x".repeat(4_001))) assertEquals(null, Formulas.read(tex, display = true))
        val prose = buildProse(line("So \$\\nosuchcommand{x}\$ is"), TroupeColors.Dark, MarkdownActions())
        assertTrue(prose.text.text, "\\nosuchcommand{x}" in prose.text.text)
        assertTrue(prose.formulas.isEmpty())
    }
}
