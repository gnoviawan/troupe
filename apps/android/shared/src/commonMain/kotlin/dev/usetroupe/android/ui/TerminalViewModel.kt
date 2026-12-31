package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.defaultLocale
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.core.model.platform.randomUuid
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
import dev.usetroupe.android.feature.projects.terminal.TerminalRowUi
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
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapLatest
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.datetime.TimeZone

/** Navigation the Terminal tab asks for. */
sealed interface TerminalNav {
    data class OpenSession(val terminalId: String) : TerminalNav

    /** Restart: the new terminal takes the exited one's place, so back still returns to the list. */
    data class ReplaceSession(val terminalId: String) : TerminalNav

    data object Back : TerminalNav

    data object OpenSnapshots : TerminalNav

    data object OpenProjects : TerminalNav

    data class Copy(val text: String) : TerminalNav

    /** Home's composer in [projectId] with [draft] in it (Send output to a chat). */
    data class NewChat(val projectId: String?, val draft: String) : TerminalNav
}

/** The project a list or an action is for. An answer that comes after the project changed belongs to the old one. */
private data class Place(val hostId: String, val projectId: String)

private data class HostSide(
    val place: Place?,
    val hub: TerminalHub?,
    val link: TerminalLinkState?,
    val set: List<TerminalSetEntry>?,
    val glances: Map<String, TerminalGlance>,
    val closing: Set<String> = emptySet(),
)

private data class ListUi(val newTerminal: NewTerminalUi? = null, val toast: ToastMessage? = null)

private data class SessionView(val back: Int = 0, val newLines: Int = 0, val sheet: SessionSheet? = null, val toast: ToastMessage? = null)

private data class SnapshotsUi(
    val expandedId: String? = null,
    val saveFirst: Boolean = true,
    val saveDraft: String? = null,
    val toast: ToastMessage? = null,
)

/** A saved screen that was deleted, and where it was, for Undo. */
private data class Deleted(val place: Place, val at: Int, val snapshot: Snapshot)

/**
 * The Terminal tab: the project's terminals, the terminal on screen, and the screens saved of them. Terminals run on the computer; the list is the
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
    private val clock: () -> Long = ::epochMillis,
    private val zone: TimeZone = TimeZone.currentSystemDefault(),
    private val locale: Locale = defaultLocale(),
) : ViewModel() {
    private val _nav = MutableSharedFlow<TerminalNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<TerminalNav> = _nav.asSharedFlow()

    /** The notes of every project read so far. A terminal on screen can belong to another project than the one of the header. */
    private val notes = MutableStateFlow<Map<Place, ProjectNotes>>(emptyMap())
    private val fontSize = MutableStateFlow(TerminalSessionUiState.DEFAULT_FONT_SIZE)
    private val listUi = MutableStateFlow(ListUi())
    private val view = MutableStateFlow(SessionView())
    private val snapUi = MutableStateFlow(SnapshotsUi())
    private val onScreen = MutableStateFlow<String?>(null)

    /** Terminals closed here that the host still lists until it sweeps an exited PTY. */
    private val closed = MutableStateFlow<Set<String>>(emptySet())

    /** Terminals asked to end, until the computer answered or counts as away. */
    private val closing = MutableStateFlow<Set<String>>(emptySet())

    /** Projects whose screens are being saved or restored. Going to another project and back does not end that. */
    private val working = MutableStateFlow<Set<Place>>(emptySet())

    /** What [openHere] waits for: the place, the folder and the command. */
    private val openingHere = HashSet<Triple<Place, String?, String?>>()
    private val exitedAt = HashMap<String, Long>()
    private val trackers = HashMap<String, LineTracker>()
    private var follow: Job? = null

    /** What each project's list held when it was last read. It is shown until the host answers again, or while it cannot. */
    private val lastSets = HashMap<Place, List<TerminalSetEntry>>()
    private var lastDeleted: Deleted? = null
    private var toastSeq = 0L

    /** The size the last session view measured: new terminals start at it. */
    private var lastSize = 80 to 24

    private val projectId: Flow<String?> = shell.map { it.project?.id }.distinctUntilChanged()

    private val hub: StateFlow<TerminalHub?> =
        combine(sessions.activeHostId, sessions.links) { id, links -> id?.takeIf { links.containsKey(it) }?.let(terminals::hub) }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), null)

    private val place: Flow<Place?> = combine(sessions.activeHostId, projectId, ::placeOf).distinctUntilChanged()

    private val hostSide: Flow<HostSide> = combine(hub, place) { h, at -> h to at }.distinctUntilChanged().flatMapLatest { (h, at) ->
        val read = at?.let(lastSets::get)
        if (h == null || at == null) {
            flowOf(HostSide(at, h, null, read, emptyMap()))
        } else {
            combine(h.link, setFor(h, at), glancesFor(h, at.projectId), closed, closing) { link, set, glances, gone, ending ->
                HostSide(at, h, link, set?.filter { it.terminalId !in gone }, glances, ending)
            }
        }
    }

    /** Time labels grow old without any news from the host. */
    private val minutes: Flow<Unit> = flow {
        while (true) {
            emit(Unit)
            delay(MINUTE_MS)
        }
    }

    val list: StateFlow<TerminalListUiState> = combine(shell, hostSide, notes, listUi, minutes) { sh, host, n, ui, _ ->
        val computer = sh.host?.name ?: "your computer"
        val away = AwayWords.isAway(sh.link.state)
        // The shell and the host's side follow a new project one after the other.
        val set = host.set.takeIf { host.place?.projectId == sh.project?.id }
        val own = placeOf(sessions.activeHostId.value, sh.project?.id)?.let(n::get)
        TerminalListUiState(
            project = sh.project,
            computerName = sh.host?.name,
            phase = TerminalMapping.phase(sh.project != null, host.hub != null, host.link, set, computer, away),
            rows = if (set == null) {
                emptyList()
            } else {
                TerminalMapping.rows(TerminalMapping.facts(set, host.glances), own?.names.orEmpty(), projectPath(), clock(), zone, locale, host.closing)
            },
            saved = TerminalMapping.saved(own?.snapshots.orEmpty(), clock(), zone, locale),
            savedCount = own?.snapshots?.size ?: 0,
            away = AwayWords.over(sh.link.state, computer),
            readOnly = (host.link as? TerminalLinkState.Live)?.write == false,
            newTerminal = ui.newTerminal?.copy(blocked = if (away) AwayWords.refused(computer) else null),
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
            combine(t.handle.screen, view, notes, fontSize, closing) { screen, v, n, font, ending ->
                Frame(screen, v, placeOf(t)?.let(n::get), font, t.id in ending)
            }
                .mapLatest { frame -> sessionState(t, frame) }
        }
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), null)

    val snapshots: StateFlow<SnapshotsUiState> = combine(shell, notes, list, snapUi, working) { sh, n, l, ui, busy ->
        val at = placeOf(sessions.activeHostId.value, sh.project?.id)
        SnapshotsUiState(
            projectName = sh.project?.name,
            snapshots = TerminalMapping.snapshots(at?.let(n::get)?.snapshots.orEmpty(), clock(), zone, locale),
            expandedId = ui.expandedId,
            openTerminals = l.rows.size,
            runningNames = l.rows.filter { it.status == TerminalStatusUi.Live }.map { it.name },
            saveFirst = ui.saveFirst,
            saveDraft = ui.saveDraft,
            readOnly = l.readOnly,
            away = l.away,
            busy = at in busy,
            toast = ui.toast,
        )
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(SUBSCRIBED_MS), SnapshotsUiState())

    init {
        viewModelScope.launch {
            place.collect { at ->
                listUi.value = ListUi()
                snapUi.value = SnapshotsUi()
                at?.let { readNotes(it) }
            }
        }
        viewModelScope.launch { notesStore.fontSize()?.let { fontSize.value = it } }
    }

    // ---- list ---------------------------------------------------------------------------------

    fun onList(event: TerminalListEvent) {
        when (event) {
            TerminalListEvent.OpenProjects -> _nav.tryEmit(TerminalNav.OpenProjects)
            is TerminalListEvent.Open -> open(event.terminalId)
            is TerminalListEvent.OpenSaved -> {
                snapUi.update { it.copy(expandedId = event.id) }
                _nav.tryEmit(TerminalNav.OpenSnapshots)
            }
            TerminalListEvent.SaveScreens -> {
                snapUi.update { it.copy(saveDraft = "") }
                _nav.tryEmit(TerminalNav.OpenSnapshots)
            }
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
        val h = hub.value
        val held = h?.open?.value?.get(terminalId)
        // One that lost its claim is joined again when it may still run; without the computer its last output is there to read.
        val again = held != null && !isAway() && statusOf(held) is TerminalStatusUi.NotOpen
        if (held != null && !again) {
            _nav.tryEmit(TerminalNav.OpenSession(terminalId))
            return
        }
        if (h == null || isAway()) {
            toastOnList(AwayWords.refused(computer()), error = true)
            return
        }
        val at = placeNow() ?: return
        if (again) h.forget(terminalId)
        viewModelScope.launch {
            val result = h.join(at.projectId, terminalId, lastSize.first, lastSize.second)
            if (placeNow() != at) return@launch
            when (result) {
                is OpenResult.Opened -> _nav.tryEmit(TerminalNav.OpenSession(terminalId))
                is OpenResult.Failed -> toastOnList(result.message, error = true)
            }
        }
    }

    /**
     * A new terminal in [cwd] (the chat menu's Open terminal here), else the project folder; it opens once
     * spawned. [run] is typed into it, as when GitHub needs a sign-in. The same tap again changes
     * nothing while the first one waits for the computer.
     */
    fun openHere(cwd: String?, run: String? = null) {
        // The hub is shared while the Terminal tab is on screen; from a chat, look it up directly.
        val h = hub.value ?: sessions.activeHostId.value?.takeIf { sessions.links.value.containsKey(it) }?.let(terminals::hub)
        val at = placeNow() ?: return
        if (h == null || isAway()) {
            toastOnList(AwayWords.refused(computer()), error = true)
            return
        }
        val asked = Triple(at, cwd, run)
        if (!openingHere.add(asked)) return
        viewModelScope.launch {
            val result = try {
                h.spawn(at.projectId, lastSize.first, lastSize.second, cwd ?: projectPath())
            } finally {
                openingHere -= asked
            }
            if (result is OpenResult.Opened && run != null) {
                result.terminal.handle.input(run + "\r")
                editNotes(at) { it.copy(names = it.names + (result.terminal.id to run)) }
            }
            if (placeNow() != at) return@launch
            when (result) {
                is OpenResult.Opened -> _nav.tryEmit(TerminalNav.OpenSession(result.terminal.id))
                is OpenResult.Failed -> toastOnList(result.message, error = true)
            }
        }
    }

    private fun spawnNew() {
        val pending = listUi.value.newTerminal ?: return
        if (pending.opening || isAway()) return
        val h = hub.value ?: return
        val at = placeNow() ?: return
        // Numbered before the spawn: the host's set may list the new terminal before it answers.
        val name = pending.name.trim().ifEmpty { pending.run ?: "Terminal ${list.value.rows.size + 1}" }
        editNew { it.copy(opening = true) }
        // Without a cwd the host starts the shell in its home folder (`terminal_ws/commands.rs` spawn).
        val cwd = projectPath()
        viewModelScope.launch {
            val result = h.spawn(at.projectId, lastSize.first, lastSize.second, cwd)
            if (result is OpenResult.Opened) {
                val terminal = result.terminal
                pending.run?.let { command -> terminal.handle.input(command + "\r") }
                editNotes(at) { n ->
                    val typed = pending.run?.let { listOf(HistoryEntry(it, name, clock())) }.orEmpty()
                    n.copy(names = n.names + (terminal.id to name), history = (typed + n.history).take(ProjectNotes.MAX_HISTORY))
                }
            }
            if (placeNow() != at) return@launch
            when (result) {
                is OpenResult.Opened -> {
                    listUi.update { it.copy(newTerminal = null) }
                    _nav.tryEmit(TerminalNav.OpenSession(result.terminal.id))
                }
                is OpenResult.Failed ->
                    listUi.update { ui -> ui.copy(newTerminal = ui.newTerminal?.copy(opening = false, error = result.message)) }
            }
        }
    }

    private fun toastOnList(text: String, error: Boolean = false) = listUi.update { it.copy(toast = toast(text, error = error)) }

    private fun toast(text: String, action: String? = null, error: Boolean = false) = ToastMessage(++toastSeq, text, action, error)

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
                placeOf(terminal)?.let { readNotes(it) }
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
        toastOnList((result as? OpenResult.Failed)?.message ?: "That terminal is not on this computer any more.", error = true)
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

    private data class Frame(val screen: TerminalScreen, val view: SessionView, val notes: ProjectNotes?, val fontSize: Int, val closing: Boolean)

    private suspend fun sessionState(t: OpenTerminal, frame: Frame): TerminalSessionUiState {
        val screen = frame.screen
        val back = frame.view.back.coerceIn(0, screen.scrollbackLines)
        val history = if (back > 0) t.handle.history(screen.scrollbackLines - back, minOf(back, screen.rows)) else emptyList()
        val usedRows = screen.lines.indexOfLast { it.text.isNotBlank() } + 1
        // This can run before [onScreenUpdate] notes the end.
        val ended = if (screen.status is TerminalStatus.Exited) exitedAt.getOrPut(t.id) { clock() } else null
        return TerminalSessionUiState(
            id = t.id,
            name = nameOf(t, frame.notes),
            detail = TerminalMapping.detail(screen, null),
            status = if (frame.closing) TerminalStatusUi.Closing else statusOf(t),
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
            exited = TerminalMapping.exited(screen, ended, clock(), zone, locale),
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
                record(t, tracker.input(text))
            }
            is TerminalSessionEvent.Key -> {
                toLatest()
                t.handle.key(event.key)
                tracker.key(event.key)?.let { record(t, listOf(it)) }
            }
            is TerminalSessionEvent.Control -> {
                toLatest()
                t.handle.control(event.char)
                tracker.control(event.char)
            }
            is TerminalSessionEvent.Paste -> {
                toLatest()
                t.handle.paste(event.text)
                record(t, tracker.input(event.text))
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
            TerminalSessionEvent.StartRename -> sheet(SessionSheet.Rename(nameOf(t, notesOf(t))))
            is TerminalSessionEvent.RenameDraft -> view.update { v ->
                if (v.sheet is SessionSheet.Rename) v.copy(sheet = SessionSheet.Rename(event.draft)) else v
            }
            TerminalSessionEvent.RenameSave -> {
                val draft = (view.value.sheet as? SessionSheet.Rename)?.draft?.trim() ?: return
                editNotes(t) { n -> n.copy(names = if (draft.isEmpty()) n.names - t.id else n.names + (t.id to draft)) }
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
                view.update { it.copy(sheet = null, toast = toast("Copied ${lines.size} lines")) }
            }
            TerminalSessionEvent.SendToChat -> viewModelScope.launch {
                val lines = allText(t.handle).takeLast(SEND_LINES)
                sheet(null)
                _nav.tryEmit(TerminalNav.NewChat(t.projectId, TerminalMapping.chatDraft(lines)))
            }
            TerminalSessionEvent.ShowHistory -> sheet(SessionSheet.History(TerminalMapping.history(notesOf(t).history, clock(), zone, locale)))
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
            TerminalSessionEvent.CloseTerminal -> when (statusOf(t)) {
                is TerminalStatusUi.Exited, is TerminalStatusUi.Ended -> close(t)
                else -> sheet(SessionSheet.ConfirmClose)
            }
            TerminalSessionEvent.ConfirmClose -> close(t)
            TerminalSessionEvent.ToastShown -> view.update { it.copy(toast = null) }
        }
    }

    private fun toLatest() {
        if (view.value.back != 0 || view.value.newLines != 0) view.update { it.copy(back = 0, newLines = 0) }
    }

    private fun sheet(sheet: SessionSheet?) = view.update { it.copy(sheet = sheet) }

    /** It stays in the list until the computer has ended it: one that is only gone from the phone runs on there. */
    private fun close(t: OpenTerminal) {
        sheet(null)
        val h = hub.value ?: return
        val at = placeOf(t) ?: return
        if (t.handle.screen.value.status !is TerminalStatus.Exited) {
            if (isAway()) return tell(AwayWords.refused(computer()), error = true)
            if (h.link.value !is TerminalLinkState.Live) tell("Closes once ${computer()} is connected.")
        }
        if (t.id in closing.value) return
        viewModelScope.launch {
            when {
                !end(h, at, t) -> tell(notClosed(h, t), error = true)
                onScreen.value == t.id -> _nav.tryEmit(TerminalNav.Back)
            }
        }
    }

    /**
     * Ends [t] and takes it off the list; false when it is still there. The wait is over as soon as the computer
     * counts as away: a close that comes through much later would end a shell the person works in by then.
     */
    private suspend fun end(h: TerminalHub, at: Place, t: OpenTerminal): Boolean {
        closing.update { it + t.id }
        try {
            val answer = flow { emit(t.handle.kill()) }
            val away = shell.filter { AwayWords.isAway(it.link.state) }.map { false }
            val ended = if (t.handle.screen.value.status is TerminalStatus.Exited) answer.first() else merge(answer, away).first()
            if (ended) {
                h.forget(t.id)
                closed.update { it + t.id }
                editNotes(at) { it.copy(names = it.names - t.id) }
            }
            return ended
        } finally {
            closing.update { it - t.id }
        }
    }

    private fun notClosed(h: TerminalHub, t: OpenTerminal): String {
        val away = isAway() || h.link.value !is TerminalLinkState.Live
        val other = if (onScreen.value == t.id) null else "“${nameOf(t, notesOf(t))}”"
        return if (away) {
            "${AwayWords.refused(computer())} ${other ?: "This terminal"} was not closed."
        } else {
            "${computer()} did not close ${other ?: "this terminal"}. Try again."
        }
    }

    /** Where the person is: on a terminal, or back on the list. */
    private fun tell(text: String, error: Boolean = false) {
        if (onScreen.value != null) view.update { it.copy(toast = toast(text, error = error)) } else toastOnList(text, error)
    }

    /** A new shell in the exited one's folder under its name; the exited one leaves the list. */
    private fun restart(t: OpenTerminal) {
        val h = hub.value ?: return
        val at = placeOf(t) ?: return
        val name = nameOf(t, notesOf(t))
        val cwd = t.handle.screen.value.cwd
        sheet(null)
        viewModelScope.launch {
            when (val result = h.spawn(t.projectId, lastSize.first, lastSize.second, cwd)) {
                is OpenResult.Opened -> {
                    val next = result.terminal
                    editNotes(at) { it.copy(names = it.names + (next.id to name)) }
                    _nav.tryEmit(TerminalNav.ReplaceSession(next.id))
                    if (!end(h, at, t)) tell("The old “$name” was not closed.", error = true)
                }
                is OpenResult.Failed -> view.update { it.copy(toast = toast(result.message, error = true)) }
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
            SnapshotsEvent.Save -> save()
            is SnapshotsEvent.Restore -> restore(event.id)
            is SnapshotsEvent.Delete -> delete(event.id)
            SnapshotsEvent.UndoDelete -> lastDeleted?.let { gone ->
                lastDeleted = null
                editNotes(gone.place) { n ->
                    n.copy(snapshots = n.snapshots.toMutableList().apply { add(gone.at.coerceAtMost(size), gone.snapshot) })
                }
            }
            SnapshotsEvent.ToastShown -> snapUi.update { it.copy(toast = null) }
        }
    }

    private fun save() {
        val draft = snapUi.value.saveDraft ?: return
        val at = placeNow() ?: return
        val rows = list.value.rows
        busy(at) {
            val saved = capture(draft.trim().ifEmpty { TerminalMapping.savedName(clock(), zone, locale) }, at, rows)
            editNotes(at) { it.copy(snapshots = listOf(saved) + it.snapshots) }
            if (placeNow() == at) snapUi.update { it.copy(saveDraft = null, toast = toast("Saved on this phone")) }
        }
    }

    private fun delete(id: String) {
        val at = placeNow() ?: return
        val index = currentNotes().snapshots.indexOfFirst { it.id == id }
        val snapshot = currentNotes().snapshots.getOrNull(index) ?: return
        lastDeleted = Deleted(at, index, snapshot)
        editNotes(at) { n -> n.copy(snapshots = n.snapshots.filterNot { it.id == id }) }
        snapUi.update { it.copy(expandedId = null, toast = toast("Deleted “${oneLine(snapshot.name)}”", action = "Undo")) }
    }

    private fun busy(at: Place, block: suspend () -> Unit) {
        if (at in working.value) return
        working.update { it + at }
        viewModelScope.launch {
            try {
                block()
            } finally {
                working.update { it - at }
            }
        }
    }

    /**
     * Restores [id]: optionally saves the open terminals first, kills every terminal of the
     * project (`kill`, commands.rs:201-256), then spawns each saved one in its folder (`spawn`,
     * commands.rs:47-120) with its saved output drawn above the new shell. All of it stays with the
     * project it was asked in, also when another one is chosen meanwhile.
     */
    private fun restore(id: String) {
        val snapshot = currentNotes().snapshots.firstOrNull { it.id == id } ?: return
        val h = hub.value ?: return
        val at = placeNow() ?: return
        if (isAway()) return
        val rows = list.value.rows
        val saveFirst = snapUi.value.saveFirst
        busy(at) {
            if (saveFirst && rows.isNotEmpty()) {
                val before = capture("Before restoring ${snapshot.name}", at, rows)
                editNotes(at) { it.copy(snapshots = listOf(before) + it.snapshots) }
            }
            val gone = coroutineScope {
                rows.map { row -> async { terminalFor(h, at.projectId, row.id)?.let { end(h, at, it) } == true } }.awaitAll()
            }.count { it }
            val left = rows.size - gone
            var refused = if (isAway()) AwayWords.refused(computer()) else null
            val names = HashMap<String, String>()
            for (saved in snapshot.terminals.takeIf { refused == null }.orEmpty()) {
                val preface = saved.output.takeIf { it.isNotEmpty() }?.joinToString("\r\n", postfix = "\r\n")
                val result = h.spawn(at.projectId, lastSize.first, lastSize.second, saved.cwd, preface)
                when (result) {
                    is OpenResult.Opened -> names[result.terminal.id] = saved.name
                    is OpenResult.Failed -> refused = result.message
                }
            }
            editNotes(at) { it.copy(names = it.names + names) }
            if (placeNow() != at) return@busy
            val why = refused
            if (why != null && names.isEmpty()) {
                snapUi.update { it.copy(toast = toast("Nothing was restored${if (gone == 0) "" else ", and ${openCount(gone)} closed"}. $why", error = true)) }
                return@busy
            }
            snapUi.update { it.copy(expandedId = null) }
            val part = if (why == null) "" else "${names.size} of ${snapshot.terminals.size} terminals of "
            val kept = if (left == 0) "" else ". ${openCount(left)} not closed."
            toastOnList("Restored $part“${oneLine(snapshot.name)}”$kept", error = why != null || left > 0)
            _nav.tryEmit(TerminalNav.Back)
        }
    }

    /** "1 open terminal was", "2 open terminals were". */
    private fun openCount(count: Int): String = if (count == 1) "1 open terminal was" else "$count open terminals were"

    /** [rows] as they are now: names, folders and the last lines of each. */
    private suspend fun capture(name: String, at: Place, rows: List<TerminalRowUi>): Snapshot {
        val h = hub.value
        val saved = ArrayList<SavedTerminal>()
        for (row in rows) {
            val wasOpen = h?.open?.value?.containsKey(row.id) == true
            val handle = h?.let { terminalFor(it, at.projectId, row.id) }?.handle
            val screen = handle?.screen?.value
            val output = handle?.let { allText(it).takeLast(ProjectNotes.SNAPSHOT_LINES) }.orEmpty()
            val cwd = screen?.cwd ?: lastSets[at]?.firstOrNull { it.terminalId == row.id }?.cwd
            saved += SavedTerminal(row.name, cwd, output)
            if (!wasOpen && handle != null) h.forget(row.id)
        }
        return Snapshot(randomUuid(), name, clock(), saved)
    }

    /** The terminal as it is open here, or one joined for the moment and attached (or given up on after 5 s). */
    private suspend fun terminalFor(h: TerminalHub, project: String, terminalId: String): OpenTerminal? {
        h.open.value[terminalId]?.let { return it }
        val joined = h.join(project, terminalId, lastSize.first, lastSize.second) as? OpenResult.Opened ?: return null
        withTimeoutOrNull(ATTACH_WAIT_MS) { joined.terminal.handle.screen.first { it.status != TerminalStatus.Connecting } }
        return joined.terminal
    }

    // ---- shared -------------------------------------------------------------------------------

    private fun placeOf(hostId: String?, projectId: String?): Place? =
        if (hostId != null && projectId != null) Place(hostId, projectId) else null

    /** The project [t] runs in, on the computer it was opened on: another computer resets the tab. */
    private fun placeOf(t: OpenTerminal): Place? = placeOf(sessions.activeHostId.value, t.projectId)

    private fun placeNow(): Place? = placeOf(sessions.activeHostId.value, shell.value.project?.id)

    /** What the list would say of [t], from what the host listed last. */
    private fun statusOf(t: OpenTerminal): TerminalStatusUi =
        TerminalMapping.status(t.handle.screen.value.status, placeOf(t)?.let(lastSets::get)?.firstOrNull { it.terminalId == t.id })

    private fun isAway(): Boolean = AwayWords.isAway(shell.value.link.state)

    private fun computer(): String = shell.value.host?.name ?: "Your computer"

    private fun setFor(h: TerminalHub, at: Place): Flow<List<TerminalSetEntry>?> =
        h.terminals(at.projectId)
            .map<List<TerminalSetEntry>, List<TerminalSetEntry>?> { set -> set.also { lastSets[at] = it } }
            .onStart { emit(lastSets[at]) }

    private fun glancesFor(h: TerminalHub, project: String): Flow<Map<String, TerminalGlance>> =
        h.open.map { open -> open.values.filter { it.projectId == project } }
            .distinctUntilChanged()
            .flatMapLatest { open ->
                if (open.isEmpty()) flowOf(emptyMap()) else combine(open.map { t -> glances(t.handle).map { t.id to it } }) { it.toMap() }
            }

    /** A start or an end shows at once. Output shows at most once a second, however fast a program writes. */
    private fun glances(handle: TerminalHandle): Flow<TerminalGlance> {
        val calm = handle.screen.transform { screen ->
            emit(TerminalMapping.glance(screen))
            delay(GLANCE_MS)
        }
        return combine(handle.screen.map { it.status }.distinctUntilChanged(), calm) { status, glance -> glance.copy(status = status) }
            .distinctUntilChanged()
    }

    private suspend fun allText(handle: TerminalHandle): List<String> {
        val screen = handle.screen.value
        val history: List<ScreenLine> = handle.history(0, screen.scrollbackLines)
        return TerminalMapping.text(history + screen.lines)
    }

    /** Its name as its project's list has it, also while another project's list is shown. */
    private fun nameOf(t: OpenTerminal, notes: ProjectNotes?): String {
        val listed = placeOf(t)?.let(lastSets::get).orEmpty().map { it.terminalId }.filter { it !in closed.value }
        val open = hub.value?.open?.value?.values.orEmpty().filter { it.projectId == t.projectId }.map { it.id }
        val index = (listed + (open - listed.toSet())).indexOf(t.id)
        return TerminalMapping.name(t.id, index.coerceAtLeast(0), notes?.names.orEmpty())
    }

    private fun currentNotes(): ProjectNotes = placeNow()?.let(notes.value::get) ?: ProjectNotes()

    private fun notesOf(t: OpenTerminal): ProjectNotes = placeOf(t)?.let(notes.value::get) ?: ProjectNotes()

    /** This view model is the only one that writes them, so what it read once stays true. */
    private suspend fun readNotes(at: Place) {
        if (at in notes.value) return
        val read = notesStore.load(at.hostId, at.projectId)
        notes.update { if (at in it) it else it + (at to read) }
    }

    private fun editNotes(t: OpenTerminal, change: (ProjectNotes) -> ProjectNotes) {
        placeOf(t)?.let { editNotes(it, change) }
    }

    /** The notes of [at], also when another project is shown by now. */
    private fun editNotes(at: Place, change: (ProjectNotes) -> ProjectNotes) {
        viewModelScope.launch {
            readNotes(at)
            val next = change(notes.value.getValue(at))
            notes.update { it + (at to next) }
            notesStore.save(at.hostId, at.projectId, next)
        }
    }

    private fun record(t: OpenTerminal, commands: List<String>) {
        if (commands.isEmpty()) return
        val terminalName = nameOf(t, notesOf(t))
        val now = clock()
        editNotes(t) { n ->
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
        const val GLANCE_MS = 1_000L
        const val MINUTE_MS = 60_000L
        const val ATTACH_WAIT_MS = 5_000L

        /** Send output to a chat takes the last lines, enough for an error and its context. */
        const val SEND_LINES = 100
    }
}
