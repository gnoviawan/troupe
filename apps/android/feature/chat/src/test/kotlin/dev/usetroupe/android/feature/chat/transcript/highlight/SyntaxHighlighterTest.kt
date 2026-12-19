package dev.usetroupe.android.feature.chat.transcript.highlight

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class SyntaxHighlighterTest {
    private val tsSample = "export async function refresh(store: SessionStore): Promise<Tokens> {\n" +
        "  const token = await store.get(\"refreshToken\")\n" +
        "  if (!token) throw new AuthError(\"signed out\")\n" +
        "  const res = await fetch(\"/oauth/token\", { method: \"POST\" })\n" +
        "  return JSON.stringify(42) // done\n" +
        "}"

    /** The role covering the [occurrence]th match of [needle] in [code]. */
    private fun roleOf(code: String, language: String, needle: String, occurrence: Int = 0): SyntaxRole {
        var index = -1
        repeat(occurrence + 1) { index = code.indexOf(needle, index + 1) }
        assertTrue("'$needle' not found", index >= 0)
        val spans = SyntaxHighlighter.highlight(code, language)
        val span = spans.firstOrNull { index >= it.start && index < it.end } ?: return SyntaxRole.Plain
        assertTrue("span for '$needle' ends inside it", span.end >= index + needle.length)
        return span.role
    }

    @Test
    fun typescriptMatchesTheScreenshotRoles() {
        fun role(needle: String, occurrence: Int = 0) = roleOf(tsSample, "ts", needle, occurrence)
        for (keyword in listOf("export", "async", "function", "const", "await", "if", "throw", "new", "return")) {
            assertEquals(keyword, SyntaxRole.Keyword, role(keyword))
        }
        assertEquals(SyntaxRole.Function, role("refresh"))
        assertEquals(SyntaxRole.Function, role("get"))
        assertEquals(SyntaxRole.Function, role("fetch"))
        assertEquals(SyntaxRole.Function, role("stringify"))
        assertEquals(SyntaxRole.Type, role("SessionStore"))
        assertEquals(SyntaxRole.Type, role("Promise"))
        assertEquals(SyntaxRole.Type, role("Tokens"))
        assertEquals(SyntaxRole.Type, role("AuthError"))
        assertEquals(SyntaxRole.Type, role("JSON"))
        assertEquals(SyntaxRole.String, role("\"refreshToken\""))
        assertEquals(SyntaxRole.String, role("\"/oauth/token\""))
        assertEquals(SyntaxRole.Number, role("42"))
        assertEquals(SyntaxRole.Comment, role("// done"))
        assertEquals(SyntaxRole.Plain, role("store"))
        assertEquals(SyntaxRole.Plain, role("token"))
        assertEquals(SyntaxRole.Plain, role("method"))
        assertEquals(SyntaxRole.Operator, role("="))
        assertEquals(SyntaxRole.Operator, role("!"))
        assertEquals(SyntaxRole.Punctuation, role("{"))
    }

    @Test
    fun keywordsAfterAMemberDotArePlain() {
        assertEquals(SyntaxRole.Plain, roleOf("obj.default = 1", "js", "default"))
        assertEquals(SyntaxRole.Function, roleOf("fmt.Println(x)", "go", "Println"))
    }

    @Test
    fun templateLiteralInterpolationStaysPlain() {
        val code = "const s = `a \${name} b`"
        assertEquals(SyntaxRole.String, roleOf(code, "ts", "`a "))
        assertEquals(SyntaxRole.Plain, roleOf(code, "ts", "name"))
        assertEquals(SyntaxRole.String, roleOf(code, "ts", " b`"))
    }

    @Test
    fun otherLanguages() {
        assertEquals(SyntaxRole.Keyword, roleOf("def f(x):\n    return None  # c", "python", "def"))
        assertEquals(SyntaxRole.Function, roleOf("def f(x):\n    return None  # c", "python", "f", occurrence = 1))
        assertEquals(SyntaxRole.Constant, roleOf("def f(x):\n    return None  # c", "python", "None"))
        assertEquals(SyntaxRole.Comment, roleOf("def f(x):\n    return None  # c", "python", "# c"))
        assertEquals(SyntaxRole.String, roleOf("s = \"\"\"multi\nline\"\"\"", "py", "line"))

        assertEquals(SyntaxRole.Keyword, roleOf("fun main() { val x = 'a' }", "kotlin", "fun"))
        assertEquals(SyntaxRole.String, roleOf("fun main() { val x = 'a' }", "kotlin", "'a'"))

        assertEquals(SyntaxRole.Function, roleOf("println!(\"hi\"); let r: &'a str;", "rust", "println!"))
        assertEquals(SyntaxRole.Plain, roleOf("println!(\"hi\"); let r: &'a str;", "rust", "a str", 0))

        assertEquals(SyntaxRole.Keyword, roleOf("SELECT id FROM users WHERE a = NULL", "sql", "SELECT"))
        assertEquals(SyntaxRole.Constant, roleOf("SELECT id FROM users WHERE a = NULL", "sql", "NULL"))

        assertEquals(SyntaxRole.Property, roleOf("echo \$HOME # x", "bash", "\$HOME"))
        assertEquals(SyntaxRole.Comment, roleOf("echo \$HOME # x", "bash", "# x"))

        assertEquals(SyntaxRole.Keyword, roleOf("#include <stdio.h>\nint main() {}", "c", "#include"))
    }

    @Test
    fun jsonKeysAndValues() {
        val code = "{\"a\": 1, \"b\": [true, null, \"x\"]}"
        assertEquals(SyntaxRole.Property, roleOf(code, "json", "\"a\""))
        assertEquals(SyntaxRole.Number, roleOf(code, "json", "1"))
        assertEquals(SyntaxRole.Constant, roleOf(code, "json", "true"))
        assertEquals(SyntaxRole.Constant, roleOf(code, "json", "null"))
        assertEquals(SyntaxRole.String, roleOf(code, "json", "\"x\""))
    }

    @Test
    fun yamlAndToml() {
        val yaml = "name: app\n# c\nport: 8080\nenabled: true\nlist:\n  - item"
        assertEquals(SyntaxRole.Property, roleOf(yaml, "yaml", "name"))
        assertEquals(SyntaxRole.String, roleOf(yaml, "yaml", "app"))
        assertEquals(SyntaxRole.Comment, roleOf(yaml, "yaml", "# c"))
        assertEquals(SyntaxRole.Number, roleOf(yaml, "yaml", "8080"))
        assertEquals(SyntaxRole.Constant, roleOf(yaml, "yaml", "true"))
        assertEquals(SyntaxRole.String, roleOf(yaml, "yaml", "item"))

        val toml = "[package]\nname = \"troupe\"\nversion = 1"
        assertEquals(SyntaxRole.Type, roleOf(toml, "toml", "[package]"))
        assertEquals(SyntaxRole.Property, roleOf(toml, "toml", "name"))
        assertEquals(SyntaxRole.String, roleOf(toml, "toml", "\"troupe\""))
        assertEquals(SyntaxRole.Number, roleOf(toml, "toml", "1"))
    }

    @Test
    fun markupCssDiffMarkdown() {
        val html = "<div class=\"a\">hi &amp; bye</div><!-- note -->"
        assertEquals(SyntaxRole.Tag, roleOf(html, "html", "div"))
        assertEquals(SyntaxRole.Attribute, roleOf(html, "html", "class"))
        assertEquals(SyntaxRole.String, roleOf(html, "html", "\"a\""))
        assertEquals(SyntaxRole.Plain, roleOf(html, "html", "hi"))
        assertEquals(SyntaxRole.Constant, roleOf(html, "html", "&amp;"))
        assertEquals(SyntaxRole.Comment, roleOf(html, "html", "<!-- note -->"))

        val css = ".card:hover { color: #fff; margin: -4px; }"
        assertEquals(SyntaxRole.Attribute, roleOf(css, "css", ".card"))
        assertEquals(SyntaxRole.Property, roleOf(css, "css", "color"))
        assertEquals(SyntaxRole.Number, roleOf(css, "css", "#fff"))
        assertEquals(SyntaxRole.Number, roleOf(css, "css", "-4px"))

        val diff = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-removed\n+added\n context"
        assertEquals(SyntaxRole.String, roleOf(diff, "diff", "+added"))
        assertEquals(SyntaxRole.Keyword, roleOf(diff, "diff", "-removed"))
        assertEquals(SyntaxRole.Function, roleOf(diff, "diff", "@@ -1 +1 @@"))
        assertEquals(SyntaxRole.Plain, roleOf(diff, "diff", "context"))

        val md = "# Title\nSee [docs](https://a.dev) and `code`."
        assertEquals(SyntaxRole.Heading, roleOf(md, "markdown", "# Title"))
        assertEquals(SyntaxRole.Link, roleOf(md, "markdown", "(https://a.dev)"))
        assertEquals(SyntaxRole.String, roleOf(md, "markdown", "`code`"))
    }

    @Test
    fun plainAndUnknownLanguagesGetNoSpans() {
        assertTrue(SyntaxHighlighter.isPlain(null))
        assertTrue(SyntaxHighlighter.isPlain(""))
        assertTrue(SyntaxHighlighter.isPlain("text"))
        assertTrue(SyntaxHighlighter.isPlain("TXT"))
        assertTrue(SyntaxHighlighter.isPlain("plaintext"))
        assertTrue(!SyntaxHighlighter.isPlain("ts"))
        assertEquals(emptyList<SyntaxSpan>(), SyntaxHighlighter.highlight("x = 1", "text"))
        assertEquals(emptyList<SyntaxSpan>(), SyntaxHighlighter.highlight("x = 1", null))
        assertEquals(emptyList<SyntaxSpan>(), SyntaxHighlighter.highlight("x = 1", "brainfuck"))
        assertNotEquals(emptyList<SyntaxSpan>(), SyntaxHighlighter.highlight("x = 1", "python"))
    }

    @Test
    fun spansAreWellFormedOnHostileInput() {
        val languages = listOf(
            "ts", "kotlin", "java", "swift", "rust", "go", "c", "python", "ruby", "bash", "sql",
            "json", "yaml", "toml", "css", "html", "diff", "markdown",
        )
        val fixed = listOf(
            "", "\"unterminated", "'c", "/* open comment", "`template \${a", "\${", "a /", "\\", "x = 'a\\'b'",
            "0x1F 1e-3 .5 1_000", "<div a=\"b", "<!-- x", "key: 'v", "[sec", "#", "-", "@@", "'''", "\"\"\"",
            "r#\"raw\"#", "a.b.c(", "&amp", "{\"k\":", "- [", "</", "<", "!important", "\n\n\n",
        )
        val alphabet = "ab Z9_\"'`/\\*#<>{}()[];:.,=+-!?\$&@|~%^\n\t"
        val random = Random(42)
        val generated = List(300) {
            val len = random.nextInt(0, 60)
            buildString { repeat(len) { append(alphabet[random.nextInt(alphabet.length)]) } }
        }
        for (language in languages) {
            for (input in fixed + generated) {
                val spans = SyntaxHighlighter.highlight(input, language)
                var lastEnd = 0
                for (span in spans) {
                    assertTrue("$language: $span in '$input'", span.start >= lastEnd)
                    assertTrue("$language: $span in '$input'", span.start < span.end)
                    assertTrue("$language: $span in '$input'", span.end <= input.length)
                    assertNotEquals(SyntaxRole.Plain, span.role)
                    lastEnd = span.end
                }
            }
        }
    }
}
