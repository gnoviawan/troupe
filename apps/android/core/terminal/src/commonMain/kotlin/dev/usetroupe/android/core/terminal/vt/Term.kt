package dev.usetroupe.android.core.terminal.vt

/** The scrollback the React terminal keeps (`terminal-config.ts`). */
const val SCROLLBACK: Int = 10_000

/** The cursor shape a program asked for with `DECSCUSR`. */
enum class CursorShape { Block, Underline, Bar }

/** Which pointer events a program wants reported. */
enum class MouseProtocol { None, X10, Vt200, Drag, Any }

/** How pointer reports are encoded. */
enum class MouseEncoding { Default, Sgr, SgrPixels }

/** The modes a program toggles, as xterm.js's `term.modes` reports them. */
data class Modes(
    val applicationCursorKeys: Boolean = false,
    val applicationKeypad: Boolean = false,
    val bracketedPaste: Boolean = false,
    val insert: Boolean = false,
    val origin: Boolean = false,
    val reverseWraparound: Boolean = false,
    val sendFocus: Boolean = false,
    val synchronizedOutput: Boolean = false,
    val wraparound: Boolean = true,
    val mouse: MouseProtocol = MouseProtocol.None,
    val mouseEncoding: MouseEncoding = MouseEncoding.Default,
)

/**
 * Where the cursor is and how it draws. [row] is the screen row, 0 at the top. [col] can equal
 * the column count after printing in the last column, until the next character wraps. [shape]
 * and [blink] are null until a program sets them; the terminal's setting applies.
 */
data class Cursor(
    val col: Int,
    val row: Int,
    val visible: Boolean,
    val shape: CursorShape?,
    val blink: Boolean?,
)

/**
 * A terminal's cells, fed from its PTY output: a port of Rune's `troupe-term`, which keeps what
 * xterm.js keeps for the same bytes. [cols] is at least 2 and [rows] at least 1, as xterm.js needs.
 * Not thread-safe: feed and read it from one thread.
 */
class Term(cols: Int, rows: Int, scrollback: Int = SCROLLBACK) {
    private val parser = Parser()
    private val emu = Emu(maxOf(cols, 2), maxOf(rows, 1), scrollback)

    /** Runs PTY output through the parser. A sequence split across calls continues. */
    fun advance(bytes: ByteArray) {
        parser.advance(emu, bytes)
    }

    /** Resizes the screen, as xterm.js does without reflowing wrapped lines. */
    fun resize(cols: Int, rows: Int) {
        val c = maxOf(cols, 2)
        val r = maxOf(rows, 1)
        if (c != emu.cols || r != emu.rows) emu.resize(c, r)
    }

    val cols: Int get() = emu.cols

    val rows: Int get() = emu.rows

    /** Lines kept above the screen at most. */
    val scrollback: Int get() = emu.scrollback

    /**
     * The active buffer's lines: the scrollback first (none on the alternate screen), then the
     * screen's rows from [screenStart].
     */
    val lines: List<Line> get() = emu.buf().lines

    /** The index in [lines] of the screen's top row. */
    val screenStart: Int get() = emu.buf().base(emu.rows)

    /** The screen row [row] (0 at the top). */
    fun screenLine(row: Int): Line? = if (row < 0) null else lines.getOrNull(screenStart + row)

    /**
     * Lines the active buffer has dropped from the top of its scrollback so far. A position in
     * [lines] taken earlier moves up by the difference.
     */
    val dropped: Int get() = emu.buf().dropped

    val altScreen: Boolean get() = emu.altActive

    val cursor: Cursor
        get() {
            val b = emu.buf()
            return Cursor(b.x, b.y, !emu.cursorHidden, emu.cursorShape, emu.cursorBlink)
        }

    val modes: Modes get() = emu.modes

    /** The window title the program set (OSC 0 or 2). */
    val title: String get() = emu.title

    /**
     * Bytes the terminal answers the program with (device attributes, cursor reports), to write
     * to the PTY. Clears them.
     */
    fun takeReplies(): ByteArray {
        val out = emu.replies.toString().encodeToByteArray()
        emu.replies.clear()
        return out
    }
}
