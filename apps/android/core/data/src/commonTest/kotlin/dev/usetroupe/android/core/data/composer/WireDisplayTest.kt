package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.model.ContentBlock
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.seconds
import kotlin.time.measureTime

/**
 * The cases of the web client's `lib/skills-wire-reverse.test.ts`, `canvas-pill.test.ts`,
 * `note-pill.test.ts` and `tool-pill.test.ts`: a prompt stored as the agent got it reads as its
 * sender saw it, and anything that is not exactly that framing stays as it is.
 */
class WireDisplayTest {
    private val gitPath = "/home/u/.agents/skills/git-worktree/SKILL.md"
    private val relPath = "/home/u/.agents/skills/release-version/SKILL.md"
    private val winPath = "E:\\open-source\\app\\.agents\\skills\\bmad-build\\SKILL.md"

    private fun skill(name: String) = "$SKILL_START$name$SKILL_END"

    private fun command(name: String) = PromptToken.Command(name).raw

    private fun file(name: String, path: String) = PromptToken.File(name, path).raw

    private fun context(text: String, language: String? = null) = PromptToken.Context(text, language).raw

    private fun text(text: String) = ContentBlock.Text(text)

    private fun link(uri: String, name: String) = ContentBlock.ResourceLink(uri = uri, name = name)

    private fun display(wire: String): String = wireBlocksToDisplay(listOf(text(wire))).text

    private fun assertDisplay(expected: List<ContentBlock>, vararg wire: ContentBlock) =
        assertEquals(expected, wireBlocksToDisplay(wire.toList()).blocks)

    private fun assertKept(vararg blocks: ContentBlock) = assertDisplay(blocks.toList(), *blocks)

    // ----- Skills

    @Test
    fun `a framed skill and its marker read as the skill pill`() {
        assertEquals(
            "use this ${skill("git-worktree")} now",
            display("# Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\nuse this (git-worktree) now"),
        )
        assertEquals(
            "first ${skill("git-worktree")} then ${skill("git-worktree")} and ${skill("release-version")}",
            display("# Agent Skills\n\ngit-worktree: $gitPath\nrelease-version: $relPath\n\n---\n\nfirst (git-worktree) then (git-worktree) and (release-version)"),
        )
        assertEquals(skill("bmad-build"), display("# Agent Skills\n\nbmad-build: $winPath\n\n---\n\n(bmad-build)"))
    }

    @Test
    fun `a command before the framing is a pill too`() {
        assertEquals(
            "${command("compact")} ${skill("git-worktree")} hello",
            display("/compact # Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\n(git-worktree) hello"),
        )
        assertEquals(
            "${command("compact")} ${skill("git-worktree")} hello",
            display("/compact # Agent Skills\r\n\r\ngit-worktree: $gitPath\r\n\r\n---\r\n\r\n(git-worktree) hello"),
        )
    }

    @Test
    fun `a send of skills alone reads as their pills`() {
        assertEquals(skill("git-worktree"), display("# Agent Skills\n\ngit-worktree: $gitPath"))
        assertEquals(
            "${skill("git-worktree")} ${skill("release-version")}",
            display("# Agent Skills\n\ngit-worktree: $gitPath\nrelease-version: $relPath"),
        )
    }

    @Test
    fun `text that is not exactly the skills framing stays as it is`() {
        listOf(
            "# Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\n",
            "# Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\nno markers here",
            "# Agent Skills\n\ngit-worktree: $gitPath\n\nextra\n\n---\n\n(git-worktree)",
            "# Agent Skills\n\ngit-worktree: $gitPath\n\n\n\n---\n\n(git-worktree)",
            "# Agent Skills\n\ngit-worktree:\n\n---\n\n(git-worktree)",
            "# Agent Skills\n\nnot a name: $gitPath\n\n---\n\n(git-worktree)",
            "# Agent Skills\n\n\n\n---\n\n(git-worktree)",
            "intro\n\n---\n\n(git-worktree)",
            "The agent framed it as # Agent Skills but there is no separator here",
            "hello world",
            "",
            "/compact hello",
            "/tmp is full",
            "/help",
            "/compact hi\r\nthere",
            "use this ${skill("git-worktree")} now",
        ).forEach { assertEquals(it, display(it)) }
    }

    @Test
    fun `only the skills the framing names become pills`() {
        assertEquals(
            "see (footnote) and ${skill("git-worktree")}",
            display("# Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\nsee (footnote) and (git-worktree)"),
        )
        assertEquals(
            "run ${skill("Café-review")}",
            display("# Agent Skills\n\nCafé-review: /skills/cafe/SKILL.md\n\n---\n\nrun (Café-review)"),
        )
        val deseret = "\uD801\uDC00-review"
        assertEquals("run ${skill(deseret)}", display("# Agent Skills\n\n$deseret: /skills/x/SKILL.md\n\n---\n\nrun ($deseret)"))
    }

    @Test
    fun `the framing gives back the skill paths a resend needs`() {
        val shown = wireBlocksToDisplay(
            listOf(text("# Agent Skills\n\ngit-worktree: $gitPath\nrelease-version: $relPath\n\n---\n\n(git-worktree) then (release-version)")),
        )
        assertEquals(mapOf("git-worktree" to gitPath, "release-version" to relPath), shown.skillPaths)
        assertTrue(wireBlocksToDisplay(listOf(text("plain (git-worktree)"))).skillPaths.isEmpty())
    }

    // ----- Files

    @Test
    fun `a linked file reads as its pill and keeps its link`() {
        val image = ContentBlock.Image(data = "abc", mimeType = "image/png")
        val link = link("file:///E:/work/my%20app/src/auth.ts", "auth.ts")
        val pill = file("auth.ts", "E:/work/my app/src/auth.ts")
        assertDisplay(listOf(text("compare $pill with $pill and (notes)"), image, link), text("compare (auth.ts) with (auth.ts) and (notes)"), image, link)
    }

    @Test
    fun `a file pill stands inside a framed prompt with a command`() {
        val link = link("file:///home/u/app/auth.ts", "auth.ts")
        assertDisplay(
            listOf(text("${command("review")} ${skill("git-worktree")} on ${file("auth.ts", "/home/u/app/auth.ts")}"), link),
            text("/review # Agent Skills\n\ngit-worktree: $gitPath\n\n---\n\n(git-worktree) on (auth.ts)"),
            link,
        )
    }

    @Test
    fun `a marker stays text when its link does not say one path`() {
        assertKept(text("(index.ts) vs (index.ts)"), link("file:///a/index.ts", "index.ts"), link("file:///b/index.ts", "index.ts"))
        assertKept(text("see attached"), link("file:///a/report.pdf", "report.pdf"))
        assertKept(text("(bad.ts)"), link("file:///%", "bad.ts"))
    }

    @Test
    fun `a reserved escape in a file address stays encoded`() {
        val link = link("file:///w/dir%23one/a%2Fb/a.ts", "a.ts")
        assertDisplay(listOf(text(file("a.ts", "/w/dir%23one/a%2Fb/a.ts")), link), text("(a.ts)"), link)
    }

    // ----- Quoted selections

    @Test
    fun `quoted selections read as their pills`() {
        listOf(
            "Explain ${context("call (git-worktree) first", "sh")} please",
            "${command("review")} look at ${context("first\nquote")} and ${context("second", "")}",
            "${context("only a quote")} ",
        ).forEach { shown ->
            val wire = composerWireText(shown, emptyList())
            assertTrue("(selected from the conversation):" in wire)
            assertEquals(shown.trim(), display(wire).trim())
        }
    }

    @Test
    fun `a quote beside a skill reads back whole`() {
        val shown = "Use ${skill("git-worktree")} on ${context("call (git-worktree) first", "sh")}"
        assertEquals(shown, display(composerWireText(shown, listOf(SkillRef("git-worktree", gitPath)))))
    }

    @Test
    fun `a typed marker loses the backslash the send added and a bare label stays`() {
        assertEquals("see [Context 1] here (selected from the conversation):", display("see \\[Context 1] here (selected from the conversation):"))
        val label = "Context 1 (selected from the conversation):\nno quote"
        assertEquals(label, display(label))
        assertEquals("\\[Context 1] alone", display("\\[Context 1] alone"))
    }

    @Test
    fun `a long run of backslashes is read once`() {
        val wire = "\\".repeat(60_000) + " then (selected from the conversation):"
        val took = measureTime { assertEquals(wire, display(wire)) }
        assertTrue(took < 5.seconds, "took $took")
    }

    @Test
    fun `a long run of openings that never close is read once`() {
        val wire = "\uE000".repeat(60_000)
        val took = measureTime { assertEquals(wire, display(wire)) }
        assertTrue(took < 5.seconds, "took $took")
    }

    // ----- Chats, notes, canvas layers and tools

    @Test
    fun `mentioned chats notes and layers read as pills and their context blocks go`() {
        assertDisplay(
            listOf(text("compare ${PromptToken.Conversation("Fix \"web\" <reconnect>", "sess-1").raw} with this")),
            text("compare (conversation: Fix \"web\" <reconnect> [termul-chat:sess-1]) with this"),
            text("<termul-conversation id=\"sess-1\" title=\"Fix &quot;web&quot; &lt;reconnect&gt;\">\nUser: hi\n</termul-conversation>"),
        )
        assertDisplay(
            listOf(text("see ${PromptToken.Note("Retry backs off", "note-1").raw}")),
            text("see (note: Retry backs off [troupe-note:note-1])"),
            text("<troupe-note id=\"note-1\" label=\"Retry backs off\">\nExcerpt:\n> retry backs off\n</troupe-note>"),
        )
        assertDisplay(
            listOf(text("make ${PromptToken.Canvas("Button and Card", listOf("42", "7")).raw} darker")),
            text("make (canvas: Button and Card [troupe-canvas:42,7]) darker"),
            text("<troupe-canvas ids=\"42,7\" label=\"Button and Card\">\nLayers\n- FRAME\n</troupe-canvas>"),
        )
    }

    @Test
    fun `a label with a gap note reads as the pill alone`() {
        listOf(", transcript unavailable", ", transcript omitted: context limit", ", transcript partial: earlier history unavailable").forEach { gap ->
            assertEquals("see ${PromptToken.Conversation("Old chat", "gone").raw} ", display("see (conversation: Old chat$gap [termul-chat:gone]) "))
        }
        listOf(", details unavailable: the canvas is not open", ", details unavailable: layer not found", ", details omitted: context limit").forEach { gap ->
            assertEquals(PromptToken.Canvas("Hero", listOf("3")).raw, display("(canvas: Hero$gap [troupe-canvas:3])"))
        }
    }

    @Test
    fun `what this phone sends for pills it cannot read comes back as the same pills`() {
        val shown = "${PromptToken.Conversation("Old", "s1").raw} ${PromptToken.Canvas("a (canvas: b", listOf("5")).raw} " +
            "${PromptToken.Note("Header (note\\: CTA)", "n2").raw} ${PromptToken.Tool("browser").raw}"
        assertEquals(shown, display(composerWireText(shown, emptyList())))
    }

    @Test
    fun `typed text that looks like a label stays text`() {
        assertKept(text("what is (conversation: Foo) and (conversation: Bar) [termul-chat:x]"))
        assertKept(text("(conversation: Foo [termul-chat:])"))
        assertKept(text("(note: Hero [troupe-note:bad id])"))
        assertKept(text("(canvas: Hero [troupe-canvas:012])"))
        assertKept(text("what does <termul-conversation id=\"x\" title=\"y\"> mean?"))
        assertEquals(
            "(conversation: typed ${PromptToken.Conversation("Real", "r1").raw}",
            display("(conversation: typed (conversation: Real [termul-chat:r1])"),
        )
    }

    @Test
    fun `a file name inside a label stays part of the label`() {
        val link = link("file:///w/auth.ts", "auth.ts")
        val pill = file("auth.ts", "/w/auth.ts")
        assertDisplay(
            listOf(text("see ${PromptToken.Conversation("Fix (auth.ts) crash", "s1").raw} and $pill"), link),
            text("see (conversation: Fix (auth.ts) crash [termul-chat:s1]) and (auth.ts)"),
            link,
        )
        assertDisplay(
            listOf(text("${PromptToken.Note("Review (auth.ts)", "note-9").raw} and $pill"), link),
            text("(note: Review (auth.ts) [troupe-note:note-9]) and (auth.ts)"),
            link,
        )
    }

    @Test
    fun `a tool instruction reads as its pill whichever name the server had`() {
        assertEquals("${PromptToken.Tool("orchestrate").raw} review this", display("(Use the subagent tools from the troupe MCP server) review this"))
        assertEquals(
            "${PromptToken.Tool("browser").raw} open localhost and ${PromptToken.Tool("canvas").raw}",
            display("(Use the browser tool from the termul MCP server) open localhost and (Use the canvas tools from the termul MCP server)"),
        )
    }
}
