package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalScreen
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.feature.projects.terminal.NewTerminalUi
import dev.usetroupe.android.feature.projects.terminal.SessionSheet
import dev.usetroupe.android.feature.projects.terminal.SnapshotsEvent
import dev.usetroupe.android.feature.projects.terminal.SnapshotsUiState
import dev.usetroupe.android.feature.projects.terminal.TerminalListEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalListUiState
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionEvent
import dev.usetroupe.android.feature.projects.terminal.TerminalSessionUiState
import dev.usetroupe.android.feature.projects.terminal.TerminalStatusUi
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.terminal.HistoryEntry
import dev.usetroupe.android.terminal.OpenResult
import dev.usetroupe.android.terminal.OpenTerminal
import dev.usetroupe.android.terminal.ProjectNotes
import dev.usetroupe.android.terminal.SavedTerminal
import dev.usetroupe.android.terminal.Snapshot
import dev.usetroupe.android.terminal.TerminalHandle
import dev.usetroupe.android.terminal.TerminalHub
import dev.usetroupe.android.terminal.TerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import java.time.ZoneId
import java.util.Locale
import java.util.UUID
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Navigation the Terminal tab asks for. */
sealed interface TerminalNav {
    data class OpenSession(val terminalId: String) : TerminalNav

    /** Restart: the new terminal takes the exited one's place, so back still returns to the list. */
    data class ReplaceSession(val terminalId: String) : TerminalNav

    data object Back : TerminalNav

    data object OpenSnapshots : TerminalNav

    data object OpenProjects : TerminalNav

    data class Copy(val text: String) : TerminalNav

    /** New chat on [projectId] with [draft] in its composer (Send output to a chat). */
    data class NewChat(val projectId: String?, val draft: String) : TerminalNav
}

private data class NotesFor(val hostId: String, val projectId: String, val notes: ProjectNotes)

private data class HostSide(
    val hub: TerminalHub?,
    val link: TerminalLinkState?,
    val set: List<TerminalSetEntry>?,
    val screens: Map<String, TerminalScreen>,
)

private data class ListUi(val newTerminal: NewTerminalUi? = null, val toast: String? = null)

private data class SessionView(val back: Int = 0, val newLines: Int = 0, val sheet: SessionSheet? = null, val toast: String? = null)

private data class SnapshotsUi(
    val expandedId: String? = null,
    val saveFirst: Boolean = true,
    val saveDraft: String? = null,
    val busy: Boolean = false,
    val toast: String? = null,
)

/**
 * The Terminal tab: the project's terminals (`e-terminals`), the terminal on screen
 * (`e-session`), and snapshots (`e-snapshots`). Terminals run on the computer; the list is the
 * host's `terminals` watch for the project chip's project, and a terminal opened here stays open
 * in its [TerminalHub] while the app runs, so going back to it is instant. Names, the commands
 * typed and snapshots are this phone's ([TerminalNotes]); the host has no field for them.
 *
 * The hub is made when a Terminal screen first subscribes, so a phone that never opens the tab
 * never opens `/terminal/ws`.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class TerminalViewModel(
    private val sessions: SessionPort,
    private val terminals: TerminalPort,
    private val notesStore: TerminalNotes,
    private val shell: StateFlow<ShellUiState>,
    private val clock: () -> Long = System::currentTimeMillis,
    private val zone: ZoneId = ZoneId.systemDefault(),
    private val locale: Locale = Locale.getDefault(),
) : ViewModel() {
    private val _nav = MutableSharedFlow<TerminalNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<TerminalNav> = _nav.asSharedFlow()

    private val notes = MutableStateFlow<NotesFor?>(null)
    private val fontSize = MutableStateFlow(TerminalSessionUiState.DEFAULT_FONT_SIZE)
    private val listUi = MutableStateFlow(ListUi())
    private val view = MutableStateFlow(SessionView())
    private val snapUi = MutableStateFlow(SnapshotsUi())
    private val onScreen = MutableStateFlow<String?>(null)

    /** Terminals closed here that the host still lists until it sweeps an exited PTY. */
    private val closed = MutableStateFlow<Set<String>>(emptySet())
    private val exitedAt = HashMap<String, Long>()
    private val trackers = HashMap<String, LineTracker>()
    private var follow: Job? = null

    /** The host's last set for the project chip's project: a snapshot reads unopened terminals' folders from it. */
    private var lastSet: List<TerminalSetEntry> = emptyList()

    /** The size the last session view measured: new terminals start at it. */
    private var lastSize = 80 to 24

    private val projectId: Flow<String?> = shell.map { it.project?.id }.distinctUntilChanged()

    private val hub: StateFlow<TerminalHub?> =
        combine(sessions.activeHostId, sessions.links) { id, links -> id?.takeIf { links.containsKey(it) }?.let(terminals::hub) }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), null)

    private val hostSide: Flow<HostSide> = hub.flatMapLatest { h ->
        if (h == null) {
            flowOf(HostSide(null, null, null, emptyMap()))
        } else {
            combine(h.link, setFor(h), screensFor(h), closed) { link, set, screens, gone ->
                HostSide(h, link, set?.filter { it.terminalId !in gone }, screens)
            }
        }
    }

    val list: StateFlow<TerminalListUiState> = combine(shell, hostSide, notes, listUi) { sh, host, n, ui ->
        val computer = sh.host?.name ?: "your computer"
        val facts = TerminalMapping.facts(host.set.orEmpty(), host.screens)
        TerminalListUiState(
            project = sh.project,
            computerName = sh.host?.name,
            phase = TerminalMapping.phase(sh.project != null, host.hub != null, host.link, host.set, computer),
            rows = TerminalMapping.rows(facts, n?.notes?.names.orEmpty()),
            snapshotCount = n?.notes?.snapshots?.size ?: 0,
            readOnly = (host.link as? TerminalLinkState.Live)?.write == false,
            newTerminal = ui.newTerminal,
            toast = ui.toast,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), TerminalListUiState())

    private val current: StateFlow<OpenTerminal?> =
        combine(hub.flatMapLatest { it?.open ?: flowOf(emptyMap()) }, onScreen) { open, id -> id?.let(open::get) }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), null)

    val session: StateFlow<TerminalSessionUiState?> = current.flatMapLatest { t ->
        if (t == null) {
            flowOf(null)
        } else {
            combine(t.handle.screen, view, notes, fontSize) { screen, v, n, font -> Frame(screen, v, n?.notes, font) }
                .mapLatest { frame -> sessionState(t, frame) }
        }
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), null)

    val snapshots: StateFlow<SnapshotsUiState> = combine(shell, notes, list, snapUi) { sh, n, l, ui ->
        SnapshotsUiState(
            projectName = sh.project?.name,
            snapshots = TerminalMapping.snapshots(n?.notes?.snapshots.orEmpty(), clock(), zone, locale),
            expandedId = ui.expandedId,
            openTerminals = l.rows.size,
            runningNames = l.rows.filter { it.status == TerminalStatusUi.Live }.map { it.name },
            saveFirst = ui.saveFirst,
            saveDraft = ui.saveDraft,
            readOnly = l.readOnly,
            busy = ui.busy,
            toast = ui.toast,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), SnapshotsUiState())

    init {
        viewModelScope.launch {
            combine(sessions.activeHostId, projectId) { host, project -> if (host != null && project != null) host to project else null }
                .distinctUntilChanged()
                .collect { key -> notes.value = key?.let { (host, project) -> NotesFor(host, project, notesStore.load(host, project)) } }
        }
        viewModelScope.launch { notesStore.fontSize()?.let { fontSize.value = it } }
    }

    // ---- list ---------------------------------------------------------------------------------

    fun onList(event: TerminalListEvent) {
        when (event) {
            TerminalListEvent.OpenProjects -> _nav.tryEmit(TerminalNav.OpenProjects)
            is TerminalListEvent.Open -> open(event.terminalId)
            TerminalListEvent.OpenSnapshots -> _nav.tryEmit(TerminalNav.OpenSnapshots)
            TerminalListEvent.NewTerminal -> listUi.update {
                it.copy(
                    newTerminal = NewTerminalUi(
                        recent = TerminalMapping.recent(currentNotes().history),
                        folder = projectFolder(),
                        computerName = shell.value.host?.name,
                    ),
                )
            }
            is TerminalListEvent.NewRun -> editNew { it.copy(run = event.command) }
            is TerminalListEvent.NewName -> editNew { it.copy(name = event.name) }
            TerminalListEvent.NewOpen -> spawnNew()
            TerminalListEvent.NewDismiss -> listUi.update { it.copy(newTerminal = null) }
            TerminalListEvent.ToastShown -> listUi.update { it.copy(toast = null) }
        }
    }

    private fun editNew(change: (NewTerminalUi) -> NewTerminalUi) =
        listUi.update { ui -> ui.newTerminal?.let { ui.copy(newTerminal = change(it).copy(error = null)) } ?: ui }

    private fun open(terminalId: String) {
        val h = hub.value ?: return
        if (h.open.value.containsKey(terminalId)) {
            _nav.tryEmit(TerminalNav.OpenSession(terminalId))
            return
        }
        val project = shell.value.project?.id ?: return
        viewModelScope.launch {
            when (val result = h.join(project, terminalId, lastSize.first, lastSize.second)) {
                is OpenResult.Opened -> _nav.tryEmit(TerminalNav.OpenSession(terminalId))
                is OpenResult.Failed -> listUi.update { it.copy(toast = result.message) }
            }
        }
    }

    /** A new terminal in [cwd] (the chat menu's Open terminal here), else the project folder; it opens once spawned. */
    fun openHere(cwd: String?) {
        // The hub is shared while the Terminal tab is on screen; from a chat, look it up directly.
        val h = hub.value ?: sessions.activeHostId.value?.takeIf { sessions.links.value.containsKey(it) }?.let(terminals::hub) ?: return
        val project = shell.value.project?.id ?: return
        viewModelScope.launch {
            when (val result = h.spawn(project, lastSize.first, lastSize.second, cwd ?: projectPath())) {
                is OpenResult.Opened -> _nav.tryEmit(TerminalNav.OpenSession(result.terminal.id))
                is OpenResult.Failed -> listUi.update { it.copy(toast = result.message) }
            }
        }
    }

    private fun spawnNew() {
        val pending = listUi.value.newTerminal ?: return
        if (pending.opening) return
        val h = hub.value ?: return
        val project = shell.value.project?.id ?: return
        // Numbered before the spawn: the host's set may list the new terminal before it answers.
        val fallbackName = "Terminal ${list.value.rows.size + 1}"
        editNew { it.copy(opening = true) }
        // Without a cwd the host starts the shell in its home folder (`terminal_ws/commands.rs` spawn).
        val cwd = projectPath()
        viewModelScope.launch {
            when (val result = h.spawn(project, lastSize.first, lastSize.second, cwd)) {
                is OpenResult.Opened -> {
                    val terminal = result.terminal
                    val name = pending.name.trim().ifEmpty { fallbackName }
                    editNotes { it.copy(names = it.names + (terminal.id to name)) }
                    pending.run?.let { command ->
                        terminal.handle.input(command + "\r")
                        record(terminal.id, listOf(command))
                    }
                    listUi.update { it.copy(newTerminal = null) }
                    _nav.tryEmit(TerminalNav.OpenSession(terminal.id))
                }
                is OpenResult.Failed ->
                    listUi.update { ui -> ui.copy(newTerminal = ui.newTerminal?.copy(opening = false, error = result.message)) }
            }
        }
    }

    // ---- session ------------------------------------------------------------------------------

    /** The session route shows [terminalId]; null when it leaves. Opens it here if it is not open yet. */
    fun show(terminalId: String?) {
        if (onScreen.value == terminalId) return
        onScreen.value = terminalId
        view.value = SessionView()
        follow?.cancel()
        follow = terminalId?.let { id ->
            viewModelScope.launch {
                val h = hub.filterNotNull().first()
                val terminal = h.open.value[id] ?: joinOnScreen(h, id) ?: return@launch
                var lastTotal = -1
                terminal.handle.screen.collect { screen -> onScreenUpdate(id, screen, lastTotal).also { lastTotal = it } }
            }
        }
    }

    /** The session route for [terminalId] left; a replacing route may already show another. */
    fun hide(terminalId: String) {
        if (onScreen.value == terminalId) show(null)
    }

    private suspend fun joinOnScreen(h: TerminalHub, id: String): OpenTerminal? {
        val project = shell.value.project?.id
        val result = project?.let { h.join(it, id, lastSize.first, lastSize.second) }
        if (result is OpenResult.Opened) return result.terminal
        listUi.update { it.copy(toast = (result as? OpenResult.Failed)?.message ?: "That terminal is not on this computer any more.") }
        _nav.tryEmit(TerminalNav.Back)
        return null
    }

    /** Keeps a scrolled-back view on the same lines while output arrives, and notes when the PTY ended. */
    private fun onScreenUpdate(id: String, screen: TerminalScreen, lastTotal: Int): Int {
        if (screen.status is TerminalStatus.Exited) exitedAt.getOrPut(id) { clock() }
        val total = screen.scrollbackLines + screen.droppedLines
        val grew = if (lastTotal >= 0) total - lastTotal else 0
        if (grew > 0) {
            view.update { v ->
                if (v.back == 0) v else v.copy(back = (v.back + grew).coerceAtMost(screen.scrollbackLines), newLines = v.newLines + grew)
            }
        }
        return total
    }

    private data class Frame(val screen: TerminalScreen, val view: SessionView, val notes: ProjectNotes?, val fontSize: Int)

    private suspend fun sessionState(t: OpenTerminal, frame: Frame): TerminalSessionUiState {
        val screen = frame.screen
        val back = frame.view.back.coerceIn(0, screen.scrollbackLines)
        val history = if (back > 0) t.handle.history(screen.scrollbackLines - back, minOf(back, screen.rows)) else emptyList()
        val usedRows = screen.lines.indexOfLast { it.text.isNotBlank() } + 1
        return TerminalSessionUiState(
            id = t.id,
            name = nameOf(t.id, frame.notes),
            detail = TerminalMapping.detail(screen, null),
            status = TerminalMapping.status(screen, null),
            cols = screen.cols,
            rows = screen.rows,
            lines = TerminalMapping.window(history, screen, back),
            cursor = screen.cursor.takeIf { back == 0 && it.visible },
            scrolledBack = back,
            newLines = frame.view.newLines,
            scrollbackLines = screen.scrollbackLines,
            readOnly = screen.readOnly,
            fontSize = frame.fontSize,
            totalLines = screen.scrollbackLines + usedRows,
            exited = TerminalMapping.exited(screen, exitedAt[t.id], clock(), zone, locale),
            sheet = frame.view.sheet,
            toast = frame.view.toast,
        )
    }

    fun onSession(event: TerminalSessionEvent) {
        if (event == TerminalSessionEvent.Back) {
            _nav.tryEmit(TerminalNav.Back)
            return
        }
        val t = current.value ?: return
        val tracker = trackers.getOrPut(t.id) { LineTracker() }
        when (event) {
            TerminalSessionEvent.Back -> Unit
            is TerminalSessionEvent.Input -> {
                val text = event.text.replace("\r\n", "\r").replace('\n', '\r')
                toLatest()
                t.handle.input(text)
                record(t.id, tracker.input(text))
            }
            is TerminalSessionEvent.Key -> {
                toLatest()
                t.handle.key(event.key)
                tracker.key(event.key)?.let { record(t.id, listOf(it)) }
            }
            is TerminalSessionEvent.Control -> {
                toLatest()
                t.handle.control(event.char)
                tracker.control(event.char)
            }
            is TerminalSessionEvent.Paste -> {
                toLatest()
                t.handle.paste(event.text)
                record(t.id, tracker.input(event.text))
            }
            is TerminalSessionEvent.Resize -> {
                if (event.cols <= 0 || event.rows <= 0) return
                lastSize = event.cols to event.rows
                t.handle.resize(event.cols, event.rows)
            }
            is TerminalSessionEvent.Scroll -> view.update { v ->
                val back = (v.back + event.lines).coerceIn(0, t.handle.screen.value.scrollbackLines)
                v.copy(back = back, newLines = if (back == 0) 0 else v.newLines)
            }
            TerminalSessionEvent.JumpToLatest -> toLatest()
            is TerminalSessionEvent.FontSize -> {
                val next = (fontSize.value + event.delta)
                    .coerceIn(TerminalSessionUiState.MIN_FONT_SIZE, TerminalSessionUiState.MAX_FONT_SIZE)
                fontSize.value = next
                viewModelScope.launch { notesStore.saveFontSize(next) }
            }
            is TerminalSessionEvent.Copy -> _nav.tryEmit(TerminalNav.Copy(event.text))
            TerminalSessionEvent.OpenActions -> sheet(SessionSheet.Actions)
            TerminalSessionEvent.CloseSheet -> sheet(null)
            TerminalSessionEvent.StartRename -> sheet(SessionSheet.Rename(nameOf(t.id, currentNotes())))
            is TerminalSessionEvent.RenameDraft -> view.update { v ->
                if (v.sheet is SessionSheet.Rename) v.copy(sheet = SessionSheet.Rename(event.draft)) else v
            }
            TerminalSessionEvent.RenameSave -> {
                val draft = (view.value.sheet as? SessionSheet.Rename)?.draft?.trim() ?: return
                editNotes { n -> n.copy(names = if (draft.isEmpty()) n.names - t.id else n.names + (t.id to draft)) }
                sheet(null)
            }
            TerminalSessionEvent.Restart -> restart(t)
            TerminalSessionEvent.Clear -> {
                t.handle.clear()
                view.update { it.copy(back = 0, newLines = 0, sheet = null) }
            }
            TerminalSessionEvent.CopyAll -> viewModelScope.launch {
                val lines = allText(t.handle)
                _nav.tryEmit(TerminalNav.Copy(lines.joinToString("\n")))
                view.update { it.copy(sheet = null, toast = "Copied ${lines.size} lines") }
            }
            TerminalSessionEvent.SendToChat -> viewModelScope.launch {
                val lines = allText(t.handle).takeLast(SEND_LINES)
                sheet(null)
                _nav.tryEmit(TerminalNav.NewChat(t.projectId, "```\n${lines.joinToString("\n")}\n```\n"))
            }
            TerminalSessionEvent.ShowHistory -> sheet(SessionSheet.History(TerminalMapping.history(currentNotes().history, clock())))
            is TerminalSessionEvent.InsertHistory -> {
                toLatest()
                t.handle.input(event.command)
                tracker.typed(event.command)
                sheet(null)
            }
            TerminalSessionEvent.StopProcess -> {
                t.handle.control('C')
                tracker.control('C')
                sheet(null)
            }
            TerminalSessionEvent.CloseTerminal ->
                if (t.handle.screen.value.status == TerminalStatus.Live) sheet(SessionSheet.ConfirmClose) else close(t)
            TerminalSessionEvent.ConfirmClose -> close(t)
            TerminalSessionEvent.ToastShown -> view.update { it.copy(toast = null) }
        }
    }

    private fun toLatest() {
        if (view.value.back != 0 || view.value.newLines != 0) view.update { it.copy(back = 0, newLines = 0) }
    }

    private fun sheet(sheet: SessionSheet?) = view.update { it.copy(sheet = sheet) }

    private fun close(t: OpenTerminal) {
        t.handle.kill()
        hub.value?.forget(t.id)
        closed.update { it + t.id }
        editNotes { it.copy(names = it.names - t.id) }
        sheet(null)
        _nav.tryEmit(TerminalNav.Back)
    }

    /** A new shell in the exited one's folder under its name; the exited one leaves the list. */
    private fun restart(t: OpenTerminal) {
        val h = hub.value ?: return
        val name = nameOf(t.id, currentNotes())
        val cwd = t.handle.screen.value.cwd
        sheet(null)
        viewModelScope.launch {
            when (val result = h.spawn(t.projectId, lastSize.first, lastSize.second, cwd)) {
                is OpenResult.Opened -> {
                    val next = result.terminal
                    editNotes { it.copy(names = it.names - t.id + (next.id to name)) }
                    t.handle.kill()
                    h.forget(t.id)
                    closed.update { it + t.id }
                    _nav.tryEmit(TerminalNav.ReplaceSession(next.id))
                }
                is OpenResult.Failed -> view.update { it.copy(toast = result.message) }
            }
        }
    }

    // ---- snapshots ----------------------------------------------------------------------------

    fun onSnapshots(event: SnapshotsEvent) {
        when (event) {
            SnapshotsEvent.Back -> _nav.tryEmit(TerminalNav.Back)
            is SnapshotsEvent.Toggle -> snapUi.update { it.copy(expandedId = if (it.expandedId == event.id) null else event.id) }
            is SnapshotsEvent.SaveFirst -> snapUi.update { it.copy(saveFirst = event.on) }
            SnapshotsEvent.StartSave -> snapUi.update { it.copy(saveDraft = "") }
            is SnapshotsEvent.SaveDraft -> snapUi.update { it.copy(saveDraft = event.name) }
            SnapshotsEvent.CancelSave -> snapUi.update { it.copy(saveDraft = null) }
            SnapshotsEvent.Save -> {
                val draft = snapUi.value.saveDraft ?: return
                busy {
                    val snapshot = capture(draft.trim().ifEmpty { "Snapshot ${TerminalMapping.snapshotWhen(clock(), clock(), zone, locale)}" })
                    editNotes { it.copy(snapshots = listOf(snapshot) + it.snapshots) }
                    snapUi.update { it.copy(saveDraft = null, toast = "Snapshot saved") }
                }
            }
            is SnapshotsEvent.Restore -> restore(event.id)
            is SnapshotsEvent.Delete -> {
                editNotes { n -> n.copy(snapshots = n.snapshots.filterNot { it.id == event.id }) }
                snapUi.update { it.copy(expandedId = null, toast = "Snapshot deleted") }
            }
            SnapshotsEvent.ToastShown -> snapUi.update { it.copy(toast = null) }
        }
    }

    private fun busy(block: suspend () -> Unit) {
        if (snapUi.value.busy) return
        snapUi.update { it.copy(busy = true) }
        viewModelScope.launch {
            try {
                block()
            } finally {
                snapUi.update { it.copy(busy = false) }
            }
        }
    }

    /**
     * Restores [id]: optionally saves the open terminals first, kills every terminal of the
     * project (`kill`, commands.rs:201-256), then spawns each saved one in its folder (`spawn`,
     * commands.rs:47-120) with its saved output drawn above the new shell.
     */
    private fun restore(id: String) {
        val snapshot = currentNotes().snapshots.firstOrNull { it.id == id } ?: return
        val h = hub.value ?: return
        val project = shell.value.project?.id ?: return
        busy {
            if (snapUi.value.saveFirst && list.value.rows.isNotEmpty()) {
                val before = capture("Before restoring ${snapshot.name}")
                editNotes { it.copy(snapshots = listOf(before) + it.snapshots) }
            }
            for (row in list.value.rows) {
                val handle = handleFor(h, project, row.id) ?: continue
                handle.kill()
                h.forget(row.id)
                closed.update { it + row.id }
            }
            val names = HashMap<String, String>()
            for (saved in snapshot.terminals) {
                val preface = saved.output.takeIf { it.isNotEmpty() }?.joinToString("\r\n", postfix = "\r\n")
                val result = h.spawn(project, lastSize.first, lastSize.second, saved.cwd, preface)
                if (result is OpenResult.Opened) names[result.terminal.id] = saved.name
            }
            editNotes { it.copy(names = it.names + names) }
            snapUi.update { it.copy(expandedId = null, toast = "Restored “${snapshot.name}”") }
            _nav.tryEmit(TerminalNav.Back)
        }
    }

    /** The project's terminals as they are now: names, folders and the last lines of each. */
    private suspend fun capture(name: String): Snapshot {
        val h = hub.value
        val project = shell.value.project?.id
        val saved = ArrayList<SavedTerminal>()
        for (row in list.value.rows) {
            val wasOpen = h?.open?.value?.containsKey(row.id) == true
            val handle = if (h != null && project != null) handleFor(h, project, row.id) else null
            val screen = handle?.screen?.value
            val output = handle?.let { allText(it).takeLast(ProjectNotes.SNAPSHOT_LINES) }.orEmpty()
            saved += SavedTerminal(row.name, screen?.cwd ?: cwdOf(row.id), output)
            if (!wasOpen && handle != null) h?.forget(row.id)
        }
        return Snapshot(UUID.randomUUID().toString(), name, clock(), saved)
    }

    /** An open terminal's handle, or one joined for the moment and attached (or given up on after 5 s). */
    private suspend fun handleFor(h: TerminalHub, project: String, terminalId: String): TerminalHandle? {
        h.open.value[terminalId]?.let { return it.handle }
        val joined = h.join(project, terminalId, lastSize.first, lastSize.second) as? OpenResult.Opened ?: return null
        withTimeoutOrNull(ATTACH_WAIT_MS) { joined.terminal.handle.screen.first { it.status != TerminalStatus.Connecting } }
        return joined.terminal.handle
    }

    private fun cwdOf(terminalId: String): String? = lastSet.firstOrNull { it.terminalId == terminalId }?.cwd

    // ---- shared -------------------------------------------------------------------------------

    private fun setFor(h: TerminalHub): Flow<List<TerminalSetEntry>?> = projectId.flatMapLatest { project ->
        if (project == null) {
            flowOf(null)
        } else {
            h.terminals(project)
                .map<List<TerminalSetEntry>, List<TerminalSetEntry>?> { set -> set.also { lastSet = it } }
                .onStart { emit(null) }
        }
    }

    private fun screensFor(h: TerminalHub): Flow<Map<String, TerminalScreen>> =
        combine(h.open, projectId) { open, project -> open.values.filter { it.projectId == project } }
            .distinctUntilChanged()
            .flatMapLatest { open ->
                if (open.isEmpty()) {
                    flowOf(emptyMap())
                } else {
                    combine(open.map { t -> t.handle.screen.map { t.id to it } }) { pairs -> pairs.toMap() }
                }
            }

    private suspend fun allText(handle: TerminalHandle): List<String> {
        val screen = handle.screen.value
        val history: List<ScreenLine> = handle.history(0, screen.scrollbackLines)
        return TerminalMapping.text(history + screen.lines)
    }

    private fun nameOf(terminalId: String, notes: ProjectNotes?): String =
        notes?.names?.get(terminalId) ?: list.value.rows.firstOrNull { it.id == terminalId }?.name ?: "Terminal"

    private fun currentNotes(): ProjectNotes = notes.value?.notes ?: ProjectNotes()

    private fun editNotes(change: (ProjectNotes) -> ProjectNotes) {
        val current = notes.value ?: return
        val next = current.copy(notes = change(current.notes))
        notes.value = next
        viewModelScope.launch { notesStore.save(next.hostId, next.projectId, next.notes) }
    }

    private fun record(terminalId: String, commands: List<String>) {
        if (commands.isEmpty()) return
        val terminalName = nameOf(terminalId, currentNotes())
        val now = clock()
        editNotes { n ->
            var history = n.history
            for (command in commands) {
                if (history.firstOrNull()?.command != command) history = listOf(HistoryEntry(command, terminalName, now)) + history
            }
            n.copy(history = history.take(ProjectNotes.MAX_HISTORY))
        }
    }

    private fun projectFolder(): String? = projectPath() ?: shell.value.project?.name

    /** The project chip's folder on the host; null when the host gave the project none. */
    private fun projectPath(): String? {
        val id = shell.value.project?.id ?: return null
        return sessions.workspace.value?.projects?.value?.projects.orEmpty().firstOrNull { it.id.value == id }?.path
    }

    private companion object {
        const val SUBSCRIBED_MS = 5_000L
        const val ATTACH_WAIT_MS = 5_000L

        /** Send output to a chat takes the last lines, enough for an error and its context. */
        const val SEND_LINES = 100
    }
}
