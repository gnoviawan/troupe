package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.terminal.vt.Cell
import dev.usetroupe.android.core.terminal.vt.Cursor
import dev.usetroupe.android.core.terminal.vt.Line
import dev.usetroupe.android.core.terminal.vt.Term
import kotlin.time.Clock
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Where one attached terminal is. */
sealed interface TerminalStatus {
    /** Waiting for the attach replay: first attach, or again after the socket dropped. */
    data object Connecting : TerminalStatus

    data object Live : TerminalStatus

    /** The PTY ended (`exit` event, terminal.rs:177-181, or `snapshot.exited` on attach). */
    data class Exited(val exitCode: Int?, val signal: Int?) : TerminalStatus

    /** The host refused the attach: the claim was rotated or revoked, or the terminal is gone. */
    data class Lost(val code: String, val message: String) : TerminalStatus
}

/** One screen row. [cells] are immutable values, safe to keep after more output arrives. */
data class ScreenLine(val cells: List<Cell>, val wrapped: Boolean) {
    /** The row as text: a blank cell reads as a space, the trailing half of a wide glyph as nothing. */
    val text: String
        get() = buildString { cells.forEach { append(if (it.text.isEmpty() && it.width == 1) " " else it.text) } }.trimEnd()
}

/** What the terminal view draws, published after each burst of output. */
data class TerminalScreen(
    val terminalId: String,
    val cols: Int,
    val rows: Int,
    /** The screen rows, top to bottom: exactly [rows] of them. */
    val lines: List<ScreenLine>,
    /** Lines above the screen; read them with [TerminalSession.history]. None on the alternate screen. */
    val scrollbackLines: Int,
    val cursor: Cursor,
    val altScreen: Boolean,
    val title: String,
    val bracketedPaste: Boolean,
    val applicationCursorKeys: Boolean,
    val cwd: String?,
    val status: TerminalStatus,
    /** This device is view-only on the host: input, paste and resize are not sent. */
    val readOnly: Boolean,
    /** Lines dropped off the top of a full scrollback; with [scrollbackLines] it counts every line written. */
    val droppedLines: Int = 0,
    /** The shell the host runs, from the attach reply (`TerminalAttachResult.shell`); null before it. */
    val shell: String? = null,
    /** When the last output came in while this phone followed the terminal; null before any. Replayed output has no time. */
    val lastOutputAtMs: Long? = null,
) {
    val text: String get() = lines.joinToString("\n") { it.text }
}

/** The keys a phone keyboard lacks, for the extra-keys row. */
enum class TerminalKey { Escape, Tab, Enter, Backspace, Up, Down, Right, Left, Home, End, PageUp, PageDown, Delete }

/**
 * One terminal on a [TerminalConnection]: its PTY output parsed into cells, published as
 * [screen] snapshots, and the user's input written back. It keeps re-attaching from its cursor
 * after every reconnect until [close]. Thread-safe: every call hops to the connection's
 * confined dispatcher, in call order.
 */
class TerminalSession internal constructor(
    private val connection: TerminalConnection,
    val terminalId: String,
    cols: Int,
    rows: Int,
    private val scrollback: Int,
    private var preface: String? = null,
) : AttachSink {
    private var term = Term(cols, rows, scrollback)
    private var status: TerminalStatus = TerminalStatus.Connecting
    private var cwd: String? = null
    private var shell: String? = null
    private var lastOutputAtMs: Long? = null
    private var publishQueued = false
    private var closed = false

    private val _screen = MutableStateFlow(snapshot())

    val screen: StateFlow<TerminalScreen> = _screen.asStateFlow()

    /** Typed text, written to the PTY as is. */
    fun input(text: String) {
        if (text.isEmpty()) return
        connection.post { send(text) }
    }

    fun key(key: TerminalKey) {
        connection.post { send(encode(key, term.modes.applicationCursorKeys)) }
    }

    /** Ctrl plus a letter or one of `@[\]^_`: the C0 control it names. */
    fun control(char: Char) {
        val code = char.uppercaseChar().code
        if (code in 0x40..0x5f) connection.post { send(Char(code - 0x40).toString()) }
    }

    /**
     * Pasted text: line breaks become CR, and it is wrapped in `ESC[200~`/`ESC[201~` when the
     * program turned bracketed paste on, as xterm.js does. An end marker inside the text is
     * dropped so the paste cannot end itself early.
     */
    fun paste(text: String) {
        connection.post {
            val body = text.replace("\r\n", "\r").replace('\n', '\r').replace(PASTE_END, "")
            send(if (term.modes.bracketedPaste) PASTE_START + body + PASTE_END else body)
        }
    }

    /** The view's size changed: the screen resizes now and the PTY follows (last writer wins, #851). */
    fun resize(cols: Int, rows: Int) {
        connection.post {
            if (cols == term.cols && rows == term.rows) return@post
            term.resize(cols, rows)
            publish()
            connection.resize(terminalId, cols, rows)
        }
    }

    /**
     * Clears this view as xterm.js's `clear()` does: the cursor's row moves to the top and the
     * rows above it and the scrollback are dropped. Only this device's view changes; the PTY and
     * other devices keep theirs.
     */
    fun clear() {
        connection.post {
            val row = term.cursor.row
            val up = if (row > 0) "\u001b[${row}S\u001b[${row}A" else ""
            term.advance((up + "\u001b[3J").encodeToByteArray())
            term.takeReplies()
            publish()
        }
    }

    /** Ends the PTY for every device. True once the computer said so, or when it had ended before. */
    suspend fun kill(projectId: String): Boolean = withContext(connection.confined) {
        val done = accepting() && connection.kill(terminalId)
        when {
            done || status is TerminalStatus.Exited -> true
            // Also when the claim turned out to be refused while the kill waited for the socket.
            status is TerminalStatus.Lost && !closed && !readOnly() -> connection.killLost(projectId, terminalId)
            else -> false
        }
    }

    /** Scrollback lines [start] until [start] + [count], oldest first (index 0 is the oldest kept). */
    suspend fun history(start: Int, count: Int): List<ScreenLine> = withContext(connection.confined) {
        val end = minOf(start + count, term.screenStart)
        if (start >= end) emptyList() else (start until end).map { line(term.lines[it]) }
    }

    /** Stops following the terminal on this device. The PTY keeps running. */
    fun close() {
        connection.post {
            closed = true
            connection.detach(terminalId, this)
        }
    }

    /** Input made while the socket is down is journaled and written, in order, once it is back. */
    private fun send(text: String) {
        if (accepting()) connection.write(terminalId, text)
    }

    private fun accepting(): Boolean =
        !closed && status !is TerminalStatus.Exited && status !is TerminalStatus.Lost && !readOnly()

    private fun readOnly(): Boolean = connection.state.value.let { it is TerminalLinkState.Live && !it.write }

    // ---- AttachSink (confined) ----------------------------------------------------------------

    override fun replay(reset: Boolean, gap: Boolean, bytes: ByteArray, snapshot: TerminalStateSnapshot) {
        if (reset) term = Term(term.cols, term.rows, scrollback)
        // Output a restored snapshot kept, drawn once above the new shell's first output.
        preface?.let { term.advance(it.encodeToByteArray()) }
        preface = null
        term.advance(bytes)
        // Replayed queries were answered when they first ran: drop the emulator's answers.
        term.takeReplies()
        // What React writes after a replay that lost output (Rune `term_host.rs:30-31`).
        if (gap) term.advance(GAP_MARKER.encodeToByteArray())
        cwd = snapshot.cwd ?: cwd
        status = if (snapshot.exited) TerminalStatus.Exited(snapshot.exitCode, null) else TerminalStatus.Live
        publish()
    }

    override fun data(bytes: ByteArray) {
        lastOutputAtMs = Clock.System.now().toEpochMilliseconds()
        term.advance(bytes)
        val replies = term.takeReplies()
        if (replies.isNotEmpty()) send(replies.decodeToString())
        schedulePublish()
    }

    override fun attached(result: TerminalAttachResult) {
        cwd = result.snapshot.cwd ?: result.cwd
        shell = result.shell
        if (result.snapshot.exited) status = TerminalStatus.Exited(result.snapshot.exitCode, null)
        schedulePublish()
    }

    override fun event(event: TerminalEvent) {
        when (event) {
            is TerminalEvent.Exit -> status = TerminalStatus.Exited(event.exitCode, event.signal)
            is TerminalEvent.CwdChanged -> cwd = event.cwd
            is TerminalEvent.ExitCodeChanged, is TerminalEvent.Other -> return
        }
        schedulePublish()
    }

    override fun detached() {
        if (status == TerminalStatus.Live) {
            status = TerminalStatus.Connecting
            schedulePublish()
        }
    }

    override fun lost(code: String, message: String) {
        if (status !is TerminalStatus.Exited) status = TerminalStatus.Lost(code, message)
        publish()
    }

    /** One snapshot per burst: frames already queued are parsed before it is built. */
    private fun schedulePublish() {
        if (publishQueued) return
        publishQueued = true
        connection.scope.launch {
            publishQueued = false
            publish()
        }
    }

    private fun publish() {
        _screen.value = snapshot()
    }

    private fun snapshot(): TerminalScreen {
        val start = term.screenStart
        return TerminalScreen(
            terminalId = terminalId,
            cols = term.cols,
            rows = term.rows,
            lines = (0 until term.rows).map { row -> term.lines.getOrNull(start + row)?.let(::line) ?: BLANK_LINE },
            scrollbackLines = start,
            cursor = term.cursor,
            altScreen = term.altScreen,
            title = term.title,
            bracketedPaste = term.modes.bracketedPaste,
            applicationCursorKeys = term.modes.applicationCursorKeys,
            cwd = cwd,
            status = status,
            readOnly = readOnly(),
            droppedLines = term.dropped,
            shell = shell,
            lastOutputAtMs = lastOutputAtMs,
        )
    }

    private fun line(line: Line): ScreenLine = ScreenLine(line.cells.toList(), line.wrapped)

    private companion object {
        const val PASTE_START = "\u001b[200~"
        const val PASTE_END = "\u001b[201~"
        const val GAP_MARKER = "\u001b[33m\r\n[output gap — some history was evicted]\r\n\u001b[0m"
        val BLANK_LINE = ScreenLine(emptyList(), wrapped = false)

        /** xterm's key sequences; arrows switch to SS3 in application cursor mode (DECCKM). */
        fun encode(key: TerminalKey, applicationCursor: Boolean): String {
            val arrowPrefix = if (applicationCursor) "\u001bO" else "\u001b["
            return when (key) {
                TerminalKey.Escape -> "\u001b"
                TerminalKey.Tab -> "\t"
                TerminalKey.Enter -> "\r"
                TerminalKey.Backspace -> "\u007f"
                TerminalKey.Up -> arrowPrefix + "A"
                TerminalKey.Down -> arrowPrefix + "B"
                TerminalKey.Right -> arrowPrefix + "C"
                TerminalKey.Left -> arrowPrefix + "D"
                TerminalKey.Home -> arrowPrefix + "H"
                TerminalKey.End -> arrowPrefix + "F"
                TerminalKey.PageUp -> "\u001b[5~"
                TerminalKey.PageDown -> "\u001b[6~"
                TerminalKey.Delete -> "\u001b[3~"
            }
        }
    }
}
