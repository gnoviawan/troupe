package dev.usetroupe.android.terminal

import dev.usetroupe.android.core.data.session.ForegroundSignal
import dev.usetroupe.android.core.data.session.HostSessionManager
import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.WsResult
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalConnection
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalScreen
import dev.usetroupe.android.core.terminal.TerminalSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** One terminal session on this phone as the screens drive it: a seam over [TerminalSession]. */
interface TerminalHandle {
    val screen: StateFlow<TerminalScreen>

    fun input(text: String)

    fun key(key: TerminalKey)

    fun control(char: Char)

    fun paste(text: String)

    fun resize(cols: Int, rows: Int)

    fun clear()

    /**
     * Ends the PTY for every device. True once the computer said so, or when it had ended before. Cancelled
     * while it still waits for the computer, it is never sent.
     */
    suspend fun kill(): Boolean

    /** Stops following the terminal here; the PTY keeps running. */
    fun close()

    suspend fun history(start: Int, count: Int): List<ScreenLine>
}

/** A terminal this phone has open. [projectId] scopes it to the Terminal tab's project chip. */
data class OpenTerminal(val id: String, val projectId: String, val handle: TerminalHandle)

sealed interface OpenResult {
    data class Opened(val terminal: OpenTerminal) : OpenResult

    data class Failed(val message: String) : OpenResult
}

/** One computer's terminals: its `/terminal/ws` link, the host's set per project and the ones open here. */
interface TerminalHub {
    val link: StateFlow<TerminalLinkState>

    /** Terminals this phone has open, by id. They stay open across screens until [forget]. */
    val open: StateFlow<Map<String, OpenTerminal>>

    /** The host's `terminals` watch for [projectId] (`watch.rs` `TerminalsWatchState`, scope = project id). */
    fun terminals(projectId: String): Flow<List<TerminalSetEntry>>

    /** `spawn` with the project's default shell (no `shell` sent, `terminal.rs:279-305`), then attach. */
    suspend fun spawn(projectId: String, cols: Int, rows: Int, cwd: String? = null, preface: String? = null): OpenResult

    /** `list_preserved {projectId, terminalId}` for a claim narrowed to [terminalId], then attach. */
    suspend fun join(projectId: String, terminalId: String, cols: Int, rows: Int): OpenResult

    /** Detaches [terminalId] on this phone and drops it from [open]. */
    fun forget(terminalId: String)
}

/** The app's terminal hubs, one per started computer. */
interface TerminalPort {
    fun hub(hostId: String): TerminalHub?

    companion object {
        val None: TerminalPort = object : TerminalPort {
            override fun hub(hostId: String): TerminalHub? = null
        }
    }
}

/**
 * [TerminalPort] over the app's [HostSessionManager]: a hub per host, built the first time the
 * Terminal tab asks and rebuilt when the host's connection object changes (the host was removed
 * and paired again). The app's foreground state is every hub's visibility vote
 * (`set_visibility`, terminal.rs:36-39).
 */
class HostTerminals(
    private val manager: HostSessionManager,
    foreground: ForegroundSignal,
    private val scope: CoroutineScope,
) : TerminalPort {
    private val hubs = HashMap<String, ConnectionHub>()
    private var visible = foreground.foreground.value

    init {
        scope.launch {
            foreground.foreground.collect { shown ->
                visible = shown
                hubs.values.forEach { it.terminals.setVisible(shown) }
            }
        }
    }

    override fun hub(hostId: String): TerminalHub? {
        val connection = manager.connection(hostId) ?: return null
        hubs[hostId]?.let { if (it.host === connection) return it else it.close() }
        return ConnectionHub(connection).also {
            it.terminals.setVisible(visible)
            hubs[hostId] = it
        }
    }
}

private class ConnectionHub(val host: HostConnection) : TerminalHub {
    val terminals = TerminalConnection.forHost(host)
    private val _open = MutableStateFlow<Map<String, OpenTerminal>>(emptyMap())

    override val link: StateFlow<TerminalLinkState> get() = terminals.state
    override val open: StateFlow<Map<String, OpenTerminal>> = _open.asStateFlow()

    override fun terminals(projectId: String): Flow<List<TerminalSetEntry>> =
        host.watch(WsWatchName.Terminals, projectId).mapNotNull { (it as? WatchUpdate.Terminals)?.state?.terminals }

    override suspend fun spawn(projectId: String, cols: Int, rows: Int, cwd: String?, preface: String?): OpenResult =
        opened(projectId, terminals.spawn(projectId, cols, rows, cwd, preface))

    override suspend fun join(projectId: String, terminalId: String, cols: Int, rows: Int): OpenResult {
        _open.value[terminalId]?.let { return OpenResult.Opened(it) }
        return opened(projectId, terminals.join(projectId, terminalId, cols, rows))
    }

    override fun forget(terminalId: String) {
        val terminal = _open.value[terminalId] ?: return
        terminal.handle.close()
        _open.update { it - terminalId }
    }

    fun close() {
        _open.value.values.forEach { it.handle.close() }
        _open.value = emptyMap()
        terminals.close()
    }

    private fun opened(projectId: String, result: WsResult<TerminalSession>): OpenResult = when (result) {
        is WsResult.Ok -> {
            val terminal = OpenTerminal(result.value.terminalId, projectId, SessionHandle(result.value, projectId))
            _open.update { it + (terminal.id to terminal) }
            OpenResult.Opened(terminal)
        }
        is WsResult.Err -> OpenResult.Failed(result.error.message.ifBlank { "The computer refused the terminal." })
        is WsResult.Failed -> OpenResult.Failed("The computer did not answer. Check the connection and try again.")
    }
}

private class SessionHandle(private val session: TerminalSession, private val projectId: String) : TerminalHandle {
    override val screen: StateFlow<TerminalScreen> get() = session.screen

    override fun input(text: String) = session.input(text)

    override fun key(key: TerminalKey) = session.key(key)

    override fun control(char: Char) = session.control(char)

    override fun paste(text: String) = session.paste(text)

    override fun resize(cols: Int, rows: Int) = session.resize(cols, rows)

    override fun clear() = session.clear()

    override suspend fun kill(): Boolean = session.kill(projectId)

    override fun close() = session.close()

    override suspend fun history(start: Int, count: Int): List<ScreenLine> = session.history(start, count)
}
