package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalScreen
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.core.terminal.vt.Cell
import dev.usetroupe.android.core.terminal.vt.Cursor
import dev.usetroupe.android.core.terminal.vt.Style
import dev.usetroupe.android.terminal.OpenResult
import dev.usetroupe.android.terminal.OpenTerminal
import dev.usetroupe.android.terminal.TerminalHandle
import dev.usetroupe.android.terminal.TerminalHub
import dev.usetroupe.android.terminal.TerminalPort
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update

fun line(text: String, cols: Int = 40): ScreenLine =
    ScreenLine(text.padEnd(cols).take(cols).map { Cell(if (it == ' ') "" else it.toString(), 1, Style.DEFAULT) }, wrapped = false)

fun screen(
    id: String,
    rows: List<String> = listOf("$ "),
    status: TerminalStatus = TerminalStatus.Live,
    scrollback: Int = 0,
    dropped: Int = 0,
    readOnly: Boolean = false,
    cwd: String? = "/work/alpha-app",
    shell: String? = "/bin/zsh",
    height: Int = 4,
    lastOutputAtMs: Long? = null,
): TerminalScreen {
    val padded = (rows + List((height - rows.size).coerceAtLeast(0)) { "" }).take(height)
    return TerminalScreen(
        terminalId = id,
        cols = 40,
        rows = height,
        lines = padded.map { line(it) },
        scrollbackLines = scrollback,
        cursor = Cursor(col = 2, row = 0, visible = true, shape = null, blink = null),
        altScreen = false,
        title = "",
        bracketedPaste = false,
        applicationCursorKeys = false,
        cwd = cwd,
        status = status,
        readOnly = readOnly,
        droppedLines = dropped,
        shell = shell,
        lastOutputAtMs = lastOutputAtMs,
    )
}

/** A session whose screen the test drives; it records what the screens sent. */
class FakeHandle(initial: TerminalScreen) : TerminalHandle {
    override val screen = MutableStateFlow(initial)
    val sent = mutableListOf<String>()
    val keys = mutableListOf<TerminalKey>()
    /** What the computer answers to a kill; one that is not completed yet has not answered. */
    var killAnswer = CompletableDeferred(true)
    var killed = false
    var closed = false
    var cleared = false
    var size: Pair<Int, Int>? = null

    /** Lines above the screen, oldest first. */
    var scrollback: List<ScreenLine> = emptyList()

    override fun input(text: String) {
        sent += text
    }

    override fun key(key: TerminalKey) {
        keys += key
    }

    override fun control(char: Char) {
        sent += "^$char"
    }

    override fun paste(text: String) {
        sent += "paste:$text"
    }

    override fun resize(cols: Int, rows: Int) {
        size = cols to rows
    }

    override fun clear() {
        cleared = true
    }

    override suspend fun kill(): Boolean {
        val answer = killAnswer.await()
        killed = answer
        return answer
    }

    override fun close() {
        closed = true
    }

    override suspend fun history(start: Int, count: Int): List<ScreenLine> = scrollback.drop(start).take(count)
}

class FakeTerminalHub : TerminalHub {
    override val link = MutableStateFlow<TerminalLinkState>(TerminalLinkState.Live(write = true))
    override val open = MutableStateFlow<Map<String, OpenTerminal>>(emptyMap())

    /** Per project; null until the host's first `terminals` state arrives. */
    val sets = MutableStateFlow<Map<String, List<TerminalSetEntry>>?>(null)
    val spawned = mutableListOf<Triple<String, String?, String?>>()
    var nextId = 1
    var refuse: String? = null
    var refuseAfter = 0

    /** Every spawn and join waits for it: the moment in which the person can go elsewhere. */
    var hold: CompletableDeferred<Unit>? = null

    override fun terminals(projectId: String): Flow<List<TerminalSetEntry>> =
        sets.filterNotNull().map { it[projectId].orEmpty() }

    override suspend fun spawn(projectId: String, cols: Int, rows: Int, cwd: String?, preface: String?): OpenResult {
        hold?.await()
        refuse?.let { if (spawned.size >= refuseAfter) return OpenResult.Failed(it) }
        val id = "terminal-${nextId++}"
        spawned += Triple(id, cwd, preface)
        val terminal = OpenTerminal(id, projectId, FakeHandle(screen(id)))
        open.update { it + (id to terminal) }
        sets.update { sets -> (sets ?: emptyMap()).let { it + (projectId to it[projectId].orEmpty() + entry(id, projectId)) } }
        return OpenResult.Opened(terminal)
    }

    override suspend fun join(projectId: String, terminalId: String, cols: Int, rows: Int): OpenResult {
        open.value[terminalId]?.let { return OpenResult.Opened(it) }
        hold?.await()
        val terminal = OpenTerminal(terminalId, projectId, FakeHandle(screen(terminalId)))
        open.update { it + (terminalId to terminal) }
        return OpenResult.Opened(terminal)
    }

    override fun forget(terminalId: String) {
        open.value[terminalId]?.handle?.close()
        open.update { it - terminalId }
    }

    fun handle(id: String): FakeHandle = open.value.getValue(id).handle as FakeHandle

    companion object {
        fun entry(id: String, projectId: String, attached: Boolean = false) =
            TerminalSetEntry(id, projectId, "/work/alpha-app", attached)
    }
}

class FakeTerminalPort(private val hub: TerminalHub?) : TerminalPort {
    override fun hub(hostId: String): TerminalHub? = hub
}
