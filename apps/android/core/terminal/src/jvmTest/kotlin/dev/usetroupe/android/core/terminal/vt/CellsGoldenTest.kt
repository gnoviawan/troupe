package dev.usetroupe.android.core.terminal.vt

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Feeds the PTY recordings in Rune's `tests/fixtures` to [Term] and checks every cell, the cursor
 * and the modes at each checkpoint against the dump `@xterm/headless` made of the same bytes, as
 * `apps/rune/crates/term/tests/cells.rs` does for the Rust model.
 */
class CellsGoldenTest {
    @Test
    fun shell_screens_match_xterm() {
        replay("shell")
    }

    @Test
    fun vim_matches_xterm() {
        replay("vim")
    }

    @Test
    fun htop_matches_xterm() {
        replay("htop")
    }

    private fun replay(name: String) {
        val path = System.getProperty("troupe.termFixtures")
            ?: error("system property troupe.termFixtures is not set (see core/terminal/build.gradle.kts)")
        val dir = File(path)
        val bytes = File(dir, "$name.bin").readBytes()
        val dump = Json.parseToJsonElement(File(dir, "$name.cells").readText()).jsonObject
        val term = Term(dump.getValue("cols").jsonPrimitive.int, dump.getValue("rows").jsonPrimitive.int)
        val checkpoints = dump.getValue("checkpoints").jsonArray
        assertEquals("three checkpoints", 3, checkpoints.size)
        var fed = 0
        for ((k, element) in checkpoints.withIndex()) {
            val want = element.jsonObject
            val offset = want.getValue("offset").jsonPrimitive.int
            term.advance(bytes.copyOfRange(fed, offset))
            fed = offset
            val found = diff(term, want)
            assertTrue(
                "$name checkpoint $k (byte $offset): ${found.size} differences\n" + found.take(40).joinToString("\n"),
                found.isEmpty(),
            )
        }
    }

    /** Every difference between the terminal and one checkpoint's dump, one line each. */
    private fun diff(term: Term, want: JsonObject): List<String> {
        val out = ArrayList<String>()
        val buffer = if (term.altScreen) "alternate" else "normal"
        if (want["buffer"] != JsonPrimitive(buffer)) out.add("buffer $buffer, want ${want["buffer"]}")
        val c = term.cursor
        val cursor = JsonArray(listOf(JsonPrimitive(c.col), JsonPrimitive(c.row)))
        if (want["cursor"] != cursor) out.add("cursor $cursor, want ${want["cursor"]}")
        if (want["cursorHidden"] != JsonPrimitive(!c.visible)) {
            out.add("cursor hidden ${!c.visible}, want ${want["cursorHidden"]}")
        }
        val shape = JsonPrimitive(c.shape?.name?.lowercase())
        val blink = JsonPrimitive(c.blink)
        if (want["cursorStyle"] != shape || want["cursorBlink"] != blink) {
            out.add("cursor style $shape blink $blink, want ${want["cursorStyle"]} ${want["cursorBlink"]}")
        }
        val wantModes = want["modes"]?.jsonObject ?: JsonObject(emptyMap())
        for ((k, v) in modes(term)) {
            val expected = wantModes[k] ?: JsonNull
            if (expected != v) out.add("mode $k $v, want $expected")
        }
        val lines = want.getValue("lines").jsonArray
        if (lines.size != term.lines.size) out.add("${term.lines.size} lines, want ${lines.size}")
        for ((y, pair) in term.lines.zip(lines).withIndex()) {
            val (line, wantLine) = pair
            val wantObject = wantLine.jsonObject
            if (wantObject["wrapped"] != JsonPrimitive(line.wrapped)) {
                out.add("line $y wrapped ${line.wrapped}, want ${wantObject["wrapped"]}")
            }
            val cells = line.cells.map { cell(it) }.toMutableList()
            while (cells.isNotEmpty() && cells.last() == BLANK) cells.removeAt(cells.size - 1)
            val wantCells = wantObject.getValue("cells").jsonArray
            for (x in 0 until maxOf(cells.size, wantCells.size)) {
                val got = cells.getOrElse(x) { BLANK }
                val exp = wantCells.getOrElse(x) { BLANK }
                if (got != exp) out.add("line $y col $x: $got, want $exp")
            }
        }
        return out
    }

    private fun modes(term: Term): Map<String, JsonElement> {
        val m = term.modes
        return linkedMapOf(
            "applicationCursorKeysMode" to JsonPrimitive(m.applicationCursorKeys),
            "applicationKeypadMode" to JsonPrimitive(m.applicationKeypad),
            "bracketedPasteMode" to JsonPrimitive(m.bracketedPaste),
            "insertMode" to JsonPrimitive(m.insert),
            "mouseTrackingMode" to JsonPrimitive(m.mouse.name.lowercase()),
            "originMode" to JsonPrimitive(m.origin),
            "reverseWraparoundMode" to JsonPrimitive(m.reverseWraparound),
            "sendFocusMode" to JsonPrimitive(m.sendFocus),
            "synchronizedOutputMode" to JsonPrimitive(m.synchronizedOutput),
            "wraparoundMode" to JsonPrimitive(m.wraparound),
        )
    }

    private fun color(c: Color): JsonPrimitive = when (c) {
        Color.Default -> JsonPrimitive("d")
        is Color.Indexed -> JsonPrimitive(c.index)
        is Color.Rgb -> JsonPrimitive("#" + hex(c.r) + hex(c.g) + hex(c.b))
    }

    private fun hex(v: Int): String = v.toString(16).padStart(2, '0')

    private fun cell(c: Cell): JsonElement = JsonArray(
        listOf(JsonPrimitive(c.text), JsonPrimitive(c.width), color(c.style.fg), color(c.style.bg), JsonPrimitive(c.style.flags.bits)),
    )

    private companion object {
        val BLANK: JsonElement = JsonArray(
            listOf(JsonPrimitive(""), JsonPrimitive(1), JsonPrimitive("d"), JsonPrimitive("d"), JsonPrimitive(0)),
        )
    }
}
