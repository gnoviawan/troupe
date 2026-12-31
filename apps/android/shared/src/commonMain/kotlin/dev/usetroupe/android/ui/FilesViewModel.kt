package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.data.workspace.FileNameResults
import dev.usetroupe.android.core.data.workspace.FsEntry
import dev.usetroupe.android.core.data.workspace.GitCommit
import dev.usetroupe.android.core.data.workspace.GitCommitDetail
import dev.usetroupe.android.core.data.workspace.TextResults
import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.WritePrecondition
import dev.usetroupe.android.core.data.workspace.isReadOnly
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.feature.chat.files.CommitEvent
import dev.usetroupe.android.feature.chat.files.CommitFileUi
import dev.usetroupe.android.feature.chat.files.CommitRowUi
import dev.usetroupe.android.feature.chat.files.CommitUiState
import dev.usetroupe.android.feature.chat.files.ConflictUi
import dev.usetroupe.android.feature.chat.files.EditorUi
import dev.usetroupe.android.feature.chat.files.FileBody
import dev.usetroupe.android.feature.chat.files.FileGitStrip
import dev.usetroupe.android.feature.chat.files.FileSearchEvent
import dev.usetroupe.android.feature.chat.files.FileSearchUiState
import dev.usetroupe.android.feature.chat.files.FileViewEvent
import dev.usetroupe.android.feature.chat.files.FileViewUiState
import dev.usetroupe.android.feature.chat.files.HistoryEvent
import dev.usetroupe.android.feature.chat.files.HistoryScope
import dev.usetroupe.android.feature.chat.files.HistoryUiState
import dev.usetroupe.android.feature.chat.files.MarkdownMode
import dev.usetroupe.android.feature.chat.files.SaveState
import dev.usetroupe.android.feature.chat.files.SearchFileHitUi
import dev.usetroupe.android.feature.chat.files.SearchLineUi
import dev.usetroupe.android.feature.chat.files.SearchTextHitUi
import dev.usetroupe.android.feature.chat.files.UnifiedDiff
import dev.usetroupe.android.feature.chat.files.changeSummary
import dev.usetroupe.android.feature.chat.work.ChangedFile
import dev.usetroupe.android.feature.chat.work.FileDiffUiState
import dev.usetroupe.android.feature.projects.files.ChangesUiState
import dev.usetroupe.android.feature.projects.files.FileRowUi
import dev.usetroupe.android.feature.projects.files.FilesEvent
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.files.FilesUiState
import dev.usetroupe.android.feature.projects.files.GitHelp
import dev.usetroupe.android.feature.projects.files.GitTrouble
import dev.usetroupe.android.feature.projects.files.LoadPhase
import dev.usetroupe.android.feature.projects.files.NewEntry
import dev.usetroupe.android.feature.projects.files.TreeUiState
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.BufferOverflow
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
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Where the Files tab sends the app. */
sealed interface FilesNav {
    data class OpenFile(val path: String, val line: Int? = null) : FilesNav

    data object OpenSearch : FilesNav

    data object OpenHistory : FilesNav

    data class OpenChange(val path: String, val staged: Boolean) : FilesNav

    data class OpenCommit(val hash: String) : FilesNav

    data class OpenCommitDiff(val hash: String, val path: String) : FilesNav

    data object OpenProjects : FilesNav

    /** The project is on another branch than the last read said. It comes after the switch, whatever page shows by then. */
    data object BranchChanged : FilesNav

    /** Leave the screen on top (the viewer after Discard, a search hit already open). */
    data object Back : FilesNav

    /** A new chat in the project with [file] picked. */
    data class Mention(val projectId: String, val file: FileMention) : FilesNav

    data class Copy(val text: String) : FilesNav

    data class OpenUrl(val url: String) : FilesNav

    /** A terminal in [cwd], where Git says what the phone cannot do for it. */
    data class OpenTerminal(val cwd: String) : FilesNav
}

/** One open file: the saved text it was read with, and the editor when editing. */
internal data class FileDoc(
    val path: String,
    val body: FileBody = FileBody.Loading,
    val hash: String? = null,
    val mode: MarkdownMode = MarkdownMode.Preview,
    val wrap: Boolean = true,
    val focusLine: Int? = null,
    val editor: EditorDoc? = null,
)

internal data class EditorDoc(
    val draft: String,
    val base: String,
    val baseHash: String,
    val past: List<String> = emptyList(),
    val future: List<String> = emptyList(),
    val save: SaveState = SaveState.Clean,
    val conflict: ConflictDoc? = null,
    val confirmLeave: Boolean = false,
    val closeAfterSave: Boolean = false,
    val error: String? = null,
)

/** The host's newer text, read after `/fs/write` answered `PRECONDITION_FAILED`. */
internal data class ConflictDoc(val disk: String, val diskHash: String, val resolving: Boolean = false)

internal data class SearchDoc(
    val query: String = "",
    val filter: dev.usetroupe.android.feature.chat.files.SearchFilter = dev.usetroupe.android.feature.chat.files.SearchFilter.All,
    val matchCase: Boolean = false,
    val searching: Boolean = false,
    val names: FileNameResults? = null,
    val text: TextResults? = null,
    val error: String? = null,
)

internal data class HistoryDoc(
    val scope: HistoryScope = HistoryScope.ThisBranch,
    val limit: Int = HISTORY_PAGE,
    val loading: Boolean = false,
    val commits: List<GitCommit>? = null,
    val query: String = "",
    val searching: Boolean = false,
    val error: String? = null,
)

internal data class CommitDoc(
    val hash: String,
    val detail: GitCommitDetail? = null,
    val error: String? = null,
    val expanded: String? = null,
    val expandedHunks: Map<String, List<dev.usetroupe.android.feature.chat.work.DiffHunk>> = emptyMap(),
    val expandedNotes: Map<String, String> = emptyMap(),
    val copied: Boolean = false,
)

internal data class TreeDoc(
    val folder: String? = null,
    val entries: List<FsEntry>? = null,
    /** The last read got no answer: [entries] are from an earlier one. */
    val stale: Boolean = false,
    val error: String? = null,
    val actions: FileRowUi? = null,
    val renaming: String? = null,
    val creating: NewEntry? = null,
    val confirmDelete: FileRowUi? = null,
    val copiedPath: String? = null,
)

/** Everything the Files tab holds for one checkout. A new checkout starts a new model. */
internal data class FilesModel(
    val checkout: Checkout? = null,
    /** Null until Git answered: the tab opens on Changes when there are any. */
    val segment: FilesSegment? = null,
    /** The person chose the page, by a tap on it or by opening something on it. */
    val picked: Boolean = false,
    /** The tab was opened again without a choice: the next answer of Git picks the page. */
    val pickAgain: Boolean = false,
    val tree: TreeDoc = TreeDoc(),
    val git: GitSnapshot = GitSnapshot(),
    val changes: ChangesDoc = ChangesDoc(),
    val files: Map<String, FileDoc> = emptyMap(),
    val search: SearchDoc = SearchDoc(),
    val history: HistoryDoc = HistoryDoc(),
    val commits: Map<String, CommitDoc> = emptyMap(),
    val notice: String? = null,
    val toast: ToastMessage? = null,
    val refusedWrites: Boolean = false,
)

internal const val HISTORY_PAGE = 200
private const val HISTORY_MAX = 1000
private const val UNDO_DEPTH = 200

/**
 * The Files tab (mockups `f-*`): one folder at a time of the active project's checkout, its Git
 * changes, commit and push, branches, history and commit detail, and the files open in the
 * viewer and editor. Every request goes through [HostWorkspace.files], which rides the host's
 * `/ws` as `http.invoke` on any route, so the encrypted relay serves this tab too.
 *
 * Saving sends the hash the file was read with (`/fs/write` `expected.sha256`); a newer version
 * on the computer comes back as `PRECONDITION_FAILED` and turns into the conflict card instead of
 * overwriting it.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class FilesViewModel(
    private val sessions: SessionPort,
    private val computerName: () -> String? = { null },
    private val clock: () -> Long = ::epochMillis,
    /** Keeps each checkout's commit message while the app is closed. */
    drafts: DraftKeeper? = null,
) : ViewModel() {
    private val model = MutableStateFlow(FilesModel())
    private var searchJob: Job? = null

    /** The tab has been on screen: a new checkout reads at once instead of on the next visit. */
    private var opened = false

    /** The tab is on screen now, with the app in front. */
    private var showing = false

    /** Nobody followed the computer since the last read. */
    private var missed = false

    private val _nav = MutableSharedFlow<FilesNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<FilesNav> = _nav.asSharedFlow()

    private val computer: String get() = computerName() ?: FilesMapping.NO_NAME

    private val git = FilesGit(
        model,
        viewModelScope,
        api = { api },
        computer = { computer },
        events = object : FilesGit.Events {
            override fun branchChanged() {
                _nav.tryEmit(FilesNav.BranchChanged)
            }

            override fun committed() {
                if (model.value.history.commits != null) loadHistory()
            }

            override fun switched() = afterBranch()
        },
        keeper = drafts,
    )

    private val online: StateFlow<Boolean> = sessions.shownLink.map { it.inHeader(null, 0).state == ScopeLink.Online }
        .stateIn(viewModelScope, SharingStarted.Eagerly, true)

    /** The link itself. The header does not say a drop of less than a second, and that can swallow an answer too. */
    private val connected: Flow<Boolean> = sessions.shownLink.map { it.link is LinkState.Connected }.distinctUntilChanged()

    private val writable: Flow<Boolean> = combine(sessions.links, sessions.activeHostId) { links, id ->
        ShellMapping.canWrite(id?.let { links[it] })
    }

    private val checkouts: Flow<Checkout?> = sessions.workspace.flatMapLatest { workspace ->
        workspace?.projects?.map { checkoutOf(workspace, it) } ?: flowOf(null)
    }.distinctUntilChanged()

    private fun checkoutOf(workspace: HostWorkspace, projects: ProjectsState): Checkout? {
        val project = projects.projects.firstOrNull { it.id == projects.activeProjectId }
        return project?.path?.let { Checkout(workspace.hostId, project.id.value, project.name, it.trimEnd('/').ifEmpty { "/" }) }
    }

    val state: StateFlow<FilesUiState> = combine(model, writable, online, sessions.folderless) { m, write, on, folderless -> rootUi(m, write, away = !on, folderless) }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), FilesUiState())

    val search: StateFlow<FileSearchUiState> = model.map { searchUi(it) }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), FileSearchUiState())

    val history: StateFlow<HistoryUiState> = model.map { historyUi(it) }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), HistoryUiState())

    init {
        viewModelScope.launch { checkouts.collect(::start) }
        viewModelScope.launch { connected.drop(1).collect { back -> if (back) cameBack() } }
    }

    /** The computer is back. A read it did not answer was lost in the drop, so no list says any more that it may be old. */
    private fun cameBack() {
        model.update { it.copy(tree = it.tree.copy(stale = false), changes = it.changes.copy(stale = false)) }
        if (showing) reload()
    }

    private fun start(checkout: Checkout?) {
        if (checkout == model.value.checkout) return
        model.value = FilesModel(checkout = checkout, changes = git.start(checkout))
        checkout?.let(git::recall)
        if (checkout != null && opened) reload()
    }

    /** Puts [segment] of the app's project on the tab's first page; [checkouts] may not have said the project yet. */
    fun show(segment: FilesSegment) {
        sessions.workspace.value?.let { start(checkoutOf(it, it.projects.value)) }
        model.update { it.copy(segment = segment, picked = true, notice = null) }
    }

    private val api: WorkspaceApi? get() = sessions.workspace.value?.files

    // ---- root --------------------------------------------------------------------------------

    /** The Files tab comes on screen: read its folder and Git, drop an old error, and pick the page again unless the person did. */
    fun open() {
        opened = true
        missed = false
        model.update { it.copy(pickAgain = !it.picked, notice = null, changes = it.changes.copy(trouble = null)) }
        reload()
    }

    /** Runs while the opened tab is on screen and the app in front: an agent that changed files shows up without a tap. */
    suspend fun follow() {
        showing = true
        if (missed) reload()
        missed = false
        try {
            combine(sessions.workspace, model.map { it.checkout?.root }.distinctUntilChanged()) { workspace, root -> workspace to root }
                .flatMapLatest { (workspace, root) -> if (workspace == null || root == null) emptyFlow() else workspace.changesIn(root).drop(1) }
                .collect { reload() }
        } finally {
            showing = false
            missed = true
        }
    }

    fun onEvent(event: FilesEvent) {
        val checkout = model.value.checkout
        when (event) {
            is FilesEvent.Segment -> {
                model.update { it.copy(segment = event.segment, picked = true, notice = null) }
                if (event.segment == FilesSegment.Changes) git.refresh()
            }
            FilesEvent.OpenProjects -> _nav.tryEmit(FilesNav.OpenProjects)
            FilesEvent.Refresh -> reload()
            FilesEvent.Search -> _nav.tryEmit(FilesNav.OpenSearch)
            FilesEvent.History -> _nav.tryEmit(FilesNav.OpenHistory)
            is FilesEvent.GoTo -> browse(event.path)
            is FilesEvent.Open -> when {
                event.row.isDirectory -> browse(event.row.path)
                model.value.files[event.row.path]?.body is FileBody.Text || here() -> _nav.tryEmit(FilesNav.OpenFile(event.row.path))
            }
            is FilesEvent.Actions -> updateTree { it.copy(actions = event.row, copiedPath = null) }
            is FilesEvent.StartRename -> updateTree { it.copy(actions = null, renaming = event.row.path) }
            FilesEvent.CancelRename -> updateTree { it.copy(renaming = null) }
            is FilesEvent.Rename -> rename(event.row, event.name)
            is FilesEvent.Duplicate -> duplicate(event.row)
            is FilesEvent.CopyPath -> {
                val rel = checkout?.let { FilesMapping.relative(it.root, event.row.path) } ?: event.row.path
                updateTree { it.copy(copiedPath = event.row.path) }
                _nav.tryEmit(FilesNav.Copy(rel))
            }
            is FilesEvent.Mention -> mention(event.row.path, event.row.isDirectory)
            is FilesEvent.AskDelete -> updateTree { it.copy(actions = null, confirmDelete = event.row) }
            is FilesEvent.Delete -> delete(event.row)
            is FilesEvent.StartCreate -> model.update { it.copy(segment = FilesSegment.Files, picked = true, tree = it.tree.copy(creating = event.kind, renaming = null)) }
            is FilesEvent.Create -> create(event.kind, event.name)
            is FilesEvent.OpenChange -> when {
                event.row.path.endsWith('/') -> say("${event.row.name} is its own repository.")
                here() -> {
                    model.update { it.copy(picked = true) }
                    _nav.tryEmit(FilesNav.OpenChange(event.row.path, FilesMapping.diffsStaged(event.row, model.value.git)))
                }
            }
            is FilesEvent.TickFile -> git.tick(event.row)
            is FilesEvent.TickAll -> git.tickAll(event.tick)
            is FilesEvent.Message -> git.write(event.text)
            is FilesEvent.Help -> when (event.help) {
                GitHelp.Terminal -> checkout?.let { _nav.tryEmit(FilesNav.OpenTerminal(it.root)) }
            }
            FilesEvent.ToastGone -> model.update { it.copy(toast = null) }
            FilesEvent.Commit -> git.commit()
            FilesEvent.Push -> git.push()
            is FilesEvent.BranchSheet -> if (event.open) git.openBranches() else git.closeBranches()
            is FilesEvent.BranchQuery -> git.updateSheet { it.copy(query = event.query) }
            is FilesEvent.SwitchBranch -> git.switchTo(event.name)
            is FilesEvent.StartCreateBranch -> git.updateSheet { it.copy(creating = event.open, newName = "") }
            is FilesEvent.NewBranchName -> git.updateSheet { it.copy(newName = event.name) }
            FilesEvent.CreateBranch -> git.createBranch()
        }
    }

    private fun reload() {
        val checkout = model.value.checkout ?: return
        list(model.value.tree.folder ?: checkout.root)
        git.refresh()
    }

    private fun browse(folder: String) {
        if (folder != model.value.tree.folder && !here()) return
        model.update { it.copy(segment = FilesSegment.Files, picked = true) }
        list(folder)
    }

    /** False while the computer is away; then it says so. For what only the computer can answer. */
    private fun here(): Boolean {
        if (!online.value) say("You can open this when $computer is back.")
        return online.value
    }

    private fun say(text: String) = model.update { it.copy(toast = git.toast(text)) }

    private fun list(folder: String) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        updateTree { it.copy(folder = folder, entries = if (it.folder == folder) it.entries else null, error = null).let { t -> if (it.folder == folder) t else t.copy(stale = false, renaming = null, creating = null) } }
        viewModelScope.launch {
            val result = api.list(folder)
            model.update { m ->
                if (m.checkout != checkout || m.tree.folder != folder) return@update m
                when (result) {
                    is WorkspaceResult.Ok -> m.copy(tree = m.tree.copy(entries = result.value, stale = false, error = null))
                    is WorkspaceResult.Failed ->
                        // What was read last stays while the computer does not answer.
                        if (result.code == WorkspaceCodes.UNREACHABLE && m.tree.entries != null) m.copy(tree = m.tree.copy(stale = true))
                        else m.copy(tree = m.tree.copy(entries = null, stale = false, error = FilesMapping.unread(result, computer)))
                }
            }
        }
    }

    /** A write the computer refused for this phone marks the whole tab read-only. */
    private fun noteFailure(prefix: String, failed: WorkspaceResult.Failed) {
        model.update { it.copy(notice = "$prefix: ${failed.message}", refusedWrites = it.refusedWrites || failed.isReadOnly()) }
    }

    private fun rename(row: FileRowUi, name: String) {
        val api = api ?: return
        val target = name.trim()
        updateTree { it.copy(renaming = null) }
        if (target.isEmpty() || target == row.name || '/' in target) return
        val to = FilesMapping.join(FilesMapping.parent(row.path), target)
        viewModelScope.launch {
            when (val result = api.rename(row.path, to)) {
                is WorkspaceResult.Ok -> afterWrite()
                is WorkspaceResult.Failed -> noteFailure("Couldn't rename ${row.name}", result)
            }
        }
    }

    private fun duplicate(row: FileRowUi) {
        val api = api ?: return
        updateTree { it.copy(actions = null) }
        if (row.isDirectory) return
        val taken = model.value.tree.entries.orEmpty().map { it.name }.toSet()
        val to = FilesMapping.join(FilesMapping.parent(row.path), FilesMapping.copyName(row.name, taken))
        viewModelScope.launch {
            when (val result = api.copy(row.path, to)) {
                is WorkspaceResult.Ok -> afterWrite()
                is WorkspaceResult.Failed -> noteFailure("Couldn't duplicate ${row.name}", result)
            }
        }
    }

    private fun delete(row: FileRowUi) {
        val api = api ?: return
        updateTree { it.copy(confirmDelete = null, actions = null) }
        viewModelScope.launch {
            when (val result = api.delete(row.path, recursive = row.isDirectory)) {
                is WorkspaceResult.Ok -> {
                    model.update { m -> m.copy(files = m.files.filterKeys { it != row.path && !it.startsWith(row.path + "/") }) }
                    afterWrite()
                }
                is WorkspaceResult.Failed -> noteFailure("Couldn't delete ${row.name}", result)
            }
        }
    }

    private fun create(kind: NewEntry, name: String) {
        val api = api ?: return
        val folder = model.value.tree.folder ?: return
        val trimmed = name.trim()
        updateTree { it.copy(creating = null) }
        if (trimmed.isEmpty() || '/' in trimmed) return
        val path = FilesMapping.join(folder, trimmed)
        viewModelScope.launch {
            val result = when (kind) {
                NewEntry.Folder -> api.mkdir(path)
                NewEntry.File -> api.write(path, "", WritePrecondition.Absent)
            }
            when (result) {
                is WorkspaceResult.Ok -> {
                    afterWrite()
                    if (kind == NewEntry.File) _nav.tryEmit(FilesNav.OpenFile(path))
                }
                is WorkspaceResult.Failed -> noteFailure("Couldn't create $trimmed", result)
            }
        }
    }

    private fun afterWrite() {
        model.update { it.copy(notice = null) }
        model.value.tree.folder?.let(::list)
        git.refresh()
    }

    private fun mention(path: String, isDirectory: Boolean = false) {
        val checkout = model.value.checkout ?: return
        updateTree { it.copy(actions = null) }
        // A folder is told from a file by its trailing slash ([FileMention.isFolder]).
        val full = if (isDirectory) "$path/" else path
        _nav.tryEmit(FilesNav.Mention(checkout.projectId, FileMention(FilesMapping.relative(checkout.root, full), full)))
    }

    /** A branch change rewrites the checkout: the folder, Git and every open file read again. */
    private fun afterBranch() {
        model.update { m -> m.copy(files = m.files.filterValues { it.editor?.save == SaveState.Dirty || it.editor?.save == SaveState.Saving }) }
        reload()
    }

    private fun updateTree(change: (TreeDoc) -> TreeDoc) = model.update { it.copy(tree = change(it.tree)) }

    // ---- viewer and editor -------------------------------------------------------------------

    /** The open file at [path], read on first ask. [line] is where a search hit or link points. */
    fun file(path: String, line: Int? = null): Flow<FileViewUiState?> {
        val existing = model.value.files[path]
        if (existing == null || existing.body is FileBody.Unsupported) {
            model.update { it.copy(files = it.files + (path to FileDoc(path, focusLine = line))) }
            read(path)
        } else if (line != null) {
            updateFile(path) { it.copy(focusLine = line) }
        }
        return combine(model, writable) { m, write -> m.files[path]?.let { fileUi(m, it, write) } }.distinctUntilChanged()
    }

    private fun read(path: String) {
        val api = api ?: return
        viewModelScope.launch {
            val result = api.read(path)
            updateFile(path) { doc ->
                val text = (result as? WorkspaceResult.Ok)?.value
                doc.copy(
                    body = FilesMapping.body(path, if (text != null) WorkspaceResult.Ok(text.content) else result as WorkspaceResult.Failed),
                    hash = text?.contentHash,
                )
            }
        }
    }

    private fun updateFile(path: String, change: (FileDoc) -> FileDoc) =
        model.update { m -> m.files[path]?.let { m.copy(files = m.files + (path to change(it))) } ?: m }

    private fun updateEditor(path: String, change: (EditorDoc) -> EditorDoc) =
        updateFile(path) { doc -> doc.copy(editor = doc.editor?.let(change)) }

    fun onFile(path: String, event: FileViewEvent) {
        val doc = model.value.files[path] ?: return
        val checkout = model.value.checkout
        when (event) {
            FileViewEvent.Back -> _nav.tryEmit(FilesNav.Back)
            is FileViewEvent.Mode -> updateFile(path) { it.copy(mode = event.mode) }
            FileViewEvent.ToggleWrap -> updateFile(path) { it.copy(wrap = !it.wrap) }
            FileViewEvent.SeeChanges -> fileGit(path)?.let { (rel, staged) -> _nav.tryEmit(FilesNav.OpenChange(rel, staged)) }
            FileViewEvent.Edit -> {
                val text = (doc.body as? FileBody.Text)?.text ?: return
                val hash = doc.hash ?: return
                updateFile(path) { it.copy(editor = EditorDoc(draft = text, base = text, baseHash = hash)) }
            }
            is FileViewEvent.Draft -> updateEditor(path) { e ->
                if (e.conflict != null || e.draft == event.text) return@updateEditor e
                e.copy(draft = event.text, past = (e.past + e.draft).takeLast(UNDO_DEPTH), future = emptyList(), save = dirtyOf(event.text, e.base), error = null)
            }
            FileViewEvent.Undo -> updateEditor(path) { e ->
                val previous = e.past.lastOrNull() ?: return@updateEditor e
                e.copy(draft = previous, past = e.past.dropLast(1), future = listOf(e.draft) + e.future, save = dirtyOf(previous, e.base))
            }
            FileViewEvent.Redo -> updateEditor(path) { e ->
                val next = e.future.firstOrNull() ?: return@updateEditor e
                e.copy(draft = next, past = e.past + e.draft, future = e.future.drop(1), save = dirtyOf(next, e.base))
            }
            FileViewEvent.Save -> save(path, closeAfter = false)
            FileViewEvent.CloseEditor -> {
                val editor = doc.editor ?: return
                val saving = editor.save == SaveState.Saving
                when {
                    // The page goes when the save has landed: one that fails still has the text here.
                    // A second Back asks, so a computer that does not answer holds nobody.
                    saving && !editor.closeAfterSave -> updateEditor(path) { it.copy(closeAfterSave = true) }
                    saving || editor.save == SaveState.Dirty || editor.conflict != null -> updateEditor(path) { it.copy(confirmLeave = true) }
                    else -> updateFile(path) { it.copy(editor = null) }
                }
            }
            FileViewEvent.SaveAndClose -> {
                updateEditor(path) { it.copy(confirmLeave = false) }
                save(path, closeAfter = true)
            }
            FileViewEvent.DiscardAndClose -> updateFile(path) { it.copy(editor = null) }
            FileViewEvent.CancelClose -> updateEditor(path) { it.copy(confirmLeave = false) }
            FileViewEvent.KeepMine -> keepMine(path)
            FileViewEvent.UseTheirs -> updateFile(path) { d ->
                val editor = d.editor ?: return@updateFile d
                val conflict = editor.conflict ?: return@updateFile d
                d.copy(
                    body = FileBody.Text(conflict.disk, FilesMapping.language(path), FilesMapping.isMarkdown(path)),
                    hash = conflict.diskHash,
                    editor = EditorDoc(draft = conflict.disk, base = conflict.disk, baseHash = conflict.diskHash, past = editor.past + editor.draft),
                )
            }
            FileViewEvent.Mention -> mention(path)
            FileViewEvent.CopyPath -> _nav.tryEmit(FilesNav.Copy(checkout?.let { FilesMapping.relative(it.root, path) } ?: path))
            is FileViewEvent.OpenLink -> resolveLink(path, event.target)?.let { (target, line) -> _nav.tryEmit(FilesNav.OpenFile(target, event.line ?: line)) }
            is FileViewEvent.OpenUrl -> _nav.tryEmit(FilesNav.OpenUrl(event.url))
            FileViewEvent.Retry -> {
                updateFile(path) { it.copy(body = FileBody.Loading) }
                read(path)
            }
        }
    }

    private fun dirtyOf(draft: String, base: String): SaveState = if (draft == base) SaveState.Clean else SaveState.Dirty

    private fun save(path: String, closeAfter: Boolean) {
        val api = api ?: return
        val editor = model.value.files[path]?.editor ?: return
        if (editor.conflict != null || editor.save == SaveState.Saving) return
        if (editor.save != SaveState.Dirty) {
            if (closeAfter) updateFile(path) { it.copy(editor = null) }
            return
        }
        val draft = editor.draft
        updateEditor(path) { it.copy(save = SaveState.Saving, error = null, closeAfterSave = closeAfter) }
        viewModelScope.launch {
            when (val result = api.write(path, draft, WritePrecondition.Matches(editor.baseHash))) {
                is WorkspaceResult.Ok -> saved(path, draft)
                is WorkspaceResult.Failed -> if (result.code == WorkspaceCodes.PRECONDITION_FAILED) {
                    conflict(path)
                } else {
                    updateEditor(path) { it.copy(save = SaveState.Dirty, error = "Couldn't save: ${result.message}", closeAfterSave = false) }
                    model.update { it.copy(refusedWrites = it.refusedWrites || result.isReadOnly()) }
                }
            }
        }
    }

    /** The write landed: the saved text is the new base, with the hash the host now reports. */
    private suspend fun saved(path: String, text: String) {
        val api = api ?: return
        val hash = when (val reread = api.read(path)) {
            is WorkspaceResult.Ok -> reread.value.contentHash.takeIf { reread.value.content == text }
            is WorkspaceResult.Failed -> null
        }
        updateFile(path) { doc ->
            val editor = doc.editor
            val body = FileBody.Text(text, FilesMapping.language(path), FilesMapping.isMarkdown(path))
            when {
                editor == null -> doc.copy(body = body, hash = hash ?: doc.hash)
                editor.closeAfterSave && editor.draft == text -> doc.copy(body = body, hash = hash ?: editor.baseHash, editor = null)
                else -> doc.copy(
                    body = body,
                    hash = hash ?: editor.baseHash,
                    editor = editor.copy(
                        base = text,
                        baseHash = hash ?: editor.baseHash,
                        save = if (editor.draft == text) SaveState.Saved else SaveState.Dirty,
                    ),
                )
            }
        }
        git.refresh()
    }

    private suspend fun conflict(path: String) {
        val api = api ?: return
        when (val disk = api.read(path)) {
            is WorkspaceResult.Ok -> updateEditor(path) {
                it.copy(save = SaveState.Dirty, closeAfterSave = false, conflict = ConflictDoc(disk.value.content, disk.value.contentHash))
            }
            is WorkspaceResult.Failed -> updateEditor(path) {
                it.copy(save = SaveState.Dirty, closeAfterSave = false, error = "The file changed on the computer and couldn't be read again: ${disk.message}")
            }
        }
    }

    private fun keepMine(path: String) {
        val api = api ?: return
        val editor = model.value.files[path]?.editor ?: return
        val conflict = editor.conflict ?: return
        updateEditor(path) { it.copy(conflict = conflict.copy(resolving = true)) }
        viewModelScope.launch {
            when (val result = api.write(path, editor.draft, WritePrecondition.Matches(conflict.diskHash))) {
                is WorkspaceResult.Ok -> {
                    updateEditor(path) { it.copy(conflict = null) }
                    saved(path, editor.draft)
                }
                is WorkspaceResult.Failed -> if (result.code == WorkspaceCodes.PRECONDITION_FAILED) {
                    conflict(path)
                } else {
                    updateEditor(path) { it.copy(conflict = conflict.copy(resolving = false), error = "Couldn't save: ${result.message}") }
                }
            }
        }
    }

    /** The open file's Git path and whether its change is only staged, for "See changes". */
    private fun fileGit(path: String): Pair<String, Boolean>? {
        val m = model.value
        val checkout = m.checkout ?: return null
        val rel = FilesMapping.gitPath(FilesMapping.repoRoot(checkout, m.git), path) ?: return null
        val entries = m.git.entries.filter { it.path == rel }
        if (entries.isEmpty()) return null
        return rel to entries.none { !it.staged }
    }

    /** A relative Markdown link against the file's folder, kept inside the checkout; `#L12` or `:12` picks a line. */
    private fun resolveLink(from: String, target: String): Pair<String, Int?>? {
        val checkout = model.value.checkout ?: return null
        val clean = target.substringBefore('#').substringBefore('?')
        if (clean.isEmpty()) return null
        val line = target.substringAfter("#L", "").takeWhile { it.isDigit() }.toIntOrNull()
        val base = if (clean.startsWith("/")) {
            if (clean.startsWith(checkout.root)) clean else checkout.root + clean
        } else {
            FilesMapping.parent(from) + "/" + clean
        }
        val parts = ArrayDeque<String>()
        for (part in base.split('/')) {
            when (part) {
                "", "." -> Unit
                ".." -> parts.removeLastOrNull()
                else -> parts.addLast(part)
            }
        }
        val resolved = "/" + parts.joinToString("/")
        return if (resolved == checkout.root || resolved.startsWith(checkout.root.trimEnd('/') + "/")) resolved to line else null
    }

    // ---- git diffs ---------------------------------------------------------------------------

    /** Whether the diff of the changed file at [path] is the staged one: what the commit takes of it. */
    fun showsStaged(path: String): Boolean {
        val m = model.value
        val row = m.checkout?.let { FilesMapping.changeRows(it, m.git, m.changes.chosen) }?.firstOrNull { it.path == path } ?: return false
        return FilesMapping.diffsStaged(row, m.git)
    }

    /**
     * A changed file's full-screen diff (U01's diff screen), Previous and Next through the list. A file that is
     * staged in part and goes into the commit whole ([staged] false) shows both sides, one under the other.
     */
    fun gitDiff(path: String, staged: Boolean): Flow<FileDiffUiState?> {
        val out = MutableStateFlow<FileDiffUiState?>(null)
        val checkout = model.value.checkout ?: return out
        val api = api ?: return out
        viewModelScope.launch {
            val now = model.value
            val entries = now.git.entries.filter { it.path == path }
            val both = !staged && entries.any { it.staged } && entries.any { !it.staged }
            val sides = (if (both) listOf(true, false) else listOf(staged)).map { side ->
                side to api.diff(checkout.root, path.removePrefix(FilesMapping.prefix(checkout, now.git)), side)
            }
            val rows = FilesMapping.changeRows(checkout, now.git, now.changes.chosen)
            val index = rows.indexOfFirst { it.path == path }
            val row = rows.getOrNull(index)
            val shown = sides.map { (side, result) -> side to (result as? WorkspaceResult.Ok)?.value?.let(UnifiedDiff::parse).orEmpty() }
                .filter { (_, hunks) -> hunks.isNotEmpty() }
            val (added, removed) = UnifiedDiff.counts(shown.flatMap { (_, hunks) -> hunks })
            out.value = FileDiffUiState(
                file = ChangedFile(
                    path = path,
                    dir = FilesMapping.parent(path),
                    added = added,
                    removed = removed,
                    status = row?.let { r -> now.git.entries.firstOrNull { it.path == r.path && it.staged == staged } }?.let { FilesMapping.changedStatus(it.status) },
                ),
                edits = shown.map { (_, hunks) -> hunks },
                labels = if (both) shown.map { (side, _) -> if (side) "Staged" else "Not staged" } else emptyList(),
                missing = sides.count { (_, result) -> result is WorkspaceResult.Failed },
                position = if (index >= 0) index + 1 else 1,
                total = rows.size.coerceAtLeast(1),
                previous = rows.getOrNull(index - 1)?.path?.takeIf { index > 0 },
                next = rows.getOrNull(index + 1)?.path?.takeIf { index >= 0 },
            )
        }
        return out
    }

    /** One file of a commit full screen, Previous and Next through the commit's files. */
    fun commitDiff(hash: String, path: String): Flow<FileDiffUiState?> {
        val out = MutableStateFlow<FileDiffUiState?>(null)
        val checkout = model.value.checkout ?: return out
        val api = api ?: return out
        viewModelScope.launch {
            val files = model.value.commits[hash]?.detail?.files.orEmpty()
            val index = files.indexOfFirst { it.path == path }
            val file = files.getOrNull(index)
            val result = api.commitFileDiff(checkout.root, hash, path, file?.oldPath)
            val diff = (result as? WorkspaceResult.Ok)?.value
            val hunks = diff?.takeUnless { it.tooLarge }?.diff?.let(UnifiedDiff::parse).orEmpty()
            out.value = FileDiffUiState(
                file = ChangedFile(path, FilesMapping.parent(path), file?.added ?: 0, file?.removed ?: 0, file?.let { FilesMapping.commitStatus(it.status) }),
                edits = listOf(hunks).filter { it.isNotEmpty() },
                missing = if (diff == null || diff.tooLarge) 1 else 0,
                position = if (index >= 0) index + 1 else 1,
                total = files.size.coerceAtLeast(1),
                previous = files.getOrNull(index - 1)?.path?.takeIf { index > 0 },
                next = files.getOrNull(index + 1)?.path?.takeIf { index >= 0 },
            )
        }
        return out
    }

    // ---- search ------------------------------------------------------------------------------

    fun onSearch(event: FileSearchEvent) {
        when (event) {
            FileSearchEvent.Back -> _nav.tryEmit(FilesNav.Back)
            is FileSearchEvent.Query -> {
                model.update { it.copy(search = it.search.copy(query = event.query)) }
                runSearch(event.query)
            }
            is FileSearchEvent.Filter -> model.update { it.copy(search = it.search.copy(filter = event.filter)) }
            FileSearchEvent.ToggleMatchCase -> model.update { it.copy(search = it.search.copy(matchCase = !it.search.matchCase)) }
            is FileSearchEvent.Open -> {
                val checkout = model.value.checkout ?: return
                _nav.tryEmit(FilesNav.OpenFile(FilesMapping.join(checkout.root, event.path), event.line))
            }
        }
    }

    private fun runSearch(query: String) {
        searchJob?.cancel()
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        if (query.isBlank()) {
            model.update { it.copy(search = it.search.copy(searching = false, names = null, text = null, error = null)) }
            return
        }
        model.update { it.copy(search = it.search.copy(searching = true, error = null)) }
        searchJob = viewModelScope.launch {
            delay(SEARCH_DEBOUNCE_MS)
            val names = async { api.findFiles(checkout.root, query) }
            val text = async { api.searchText(checkout.root, query) }
            val n = names.await()
            val t = text.await()
            model.update { m ->
                if (m.search.query != query) return@update m
                val error = (n as? WorkspaceResult.Failed ?: t as? WorkspaceResult.Failed)?.message
                m.copy(search = m.search.copy(searching = false, names = (n as? WorkspaceResult.Ok)?.value, text = (t as? WorkspaceResult.Ok)?.value, error = error))
            }
        }
    }

    // ---- history and commits -----------------------------------------------------------------

    fun loadHistory() {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        val doc = model.value.history
        model.update { it.copy(history = it.history.copy(loading = true, error = null)) }
        viewModelScope.launch {
            val result = api.log(checkout.root, doc.limit, allBranches = doc.scope == HistoryScope.AllBranches)
            model.update { m ->
                if (m.checkout != checkout) return@update m
                when (result) {
                    is WorkspaceResult.Ok -> m.copy(history = m.history.copy(loading = false, commits = result.value))
                    is WorkspaceResult.Failed ->
                        if (result.code == WorkspaceCodes.UNREACHABLE && !m.history.commits.isNullOrEmpty()) m.copy(history = m.history.copy(loading = false))
                        else m.copy(history = m.history.copy(loading = false, commits = emptyList(), error = FilesMapping.unread(result, computer)))
                }
            }
        }
    }

    fun onHistory(event: HistoryEvent) {
        when (event) {
            HistoryEvent.Back -> _nav.tryEmit(FilesNav.Back)
            is HistoryEvent.Scope -> if (event.scope != model.value.history.scope) {
                model.update { it.copy(history = it.history.copy(scope = event.scope, limit = HISTORY_PAGE)) }
                loadHistory()
            }
            is HistoryEvent.Query -> model.update { it.copy(history = it.history.copy(query = event.query)) }
            is HistoryEvent.ToggleSearch -> model.update { it.copy(history = it.history.copy(searching = event.open, query = if (event.open) it.history.query else "")) }
            HistoryEvent.LoadMore -> {
                model.update { it.copy(history = it.history.copy(limit = (it.history.limit + HISTORY_PAGE).coerceAtMost(HISTORY_MAX))) }
                loadHistory()
            }
            is HistoryEvent.Open -> _nav.tryEmit(FilesNav.OpenCommit(event.hash))
        }
    }

    fun commit(hash: String): Flow<CommitUiState> {
        if (model.value.commits[hash]?.detail == null) {
            model.update { it.copy(commits = it.commits + (hash to CommitDoc(hash))) }
            loadCommit(hash)
        }
        return model.map { m -> commitUi(m, m.commits[hash] ?: CommitDoc(hash)) }.distinctUntilChanged()
    }

    private fun loadCommit(hash: String) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        viewModelScope.launch {
            val result = api.commitDetail(checkout.root, hash)
            updateCommit(hash) {
                when (result) {
                    is WorkspaceResult.Ok -> it.copy(detail = result.value, error = null)
                    is WorkspaceResult.Failed -> it.copy(error = result.message)
                }
            }
        }
    }

    private fun updateCommit(hash: String, change: (CommitDoc) -> CommitDoc) =
        model.update { m -> m.copy(commits = m.commits + (hash to change(m.commits[hash] ?: CommitDoc(hash)))) }

    fun onCommit(hash: String, event: CommitEvent) {
        val doc = model.value.commits[hash] ?: return
        when (event) {
            CommitEvent.Back -> _nav.tryEmit(FilesNav.Back)
            is CommitEvent.Toggle -> if (doc.expanded == event.path) {
                updateCommit(hash) { it.copy(expanded = null) }
            } else {
                updateCommit(hash) { it.copy(expanded = event.path) }
                if (event.path !in doc.expandedHunks && event.path !in doc.expandedNotes) expand(hash, event.path)
            }
            is CommitEvent.OpenFull -> _nav.tryEmit(FilesNav.OpenCommitDiff(hash, event.path))
            CommitEvent.CopyHash -> {
                updateCommit(hash) { it.copy(copied = true) }
                _nav.tryEmit(FilesNav.Copy(hash))
            }
            is CommitEvent.OpenParent -> _nav.tryEmit(FilesNav.OpenCommit(event.hash))
        }
    }

    private fun expand(hash: String, path: String) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        val oldPath = model.value.commits[hash]?.detail?.files?.firstOrNull { it.path == path }?.oldPath
        viewModelScope.launch {
            val result = api.commitFileDiff(checkout.root, hash, path, oldPath)
            updateCommit(hash) { doc ->
                when {
                    result is WorkspaceResult.Failed -> doc.copy(expandedNotes = doc.expandedNotes + (path to "Couldn't read this diff: ${result.message}"))
                    (result as WorkspaceResult.Ok).value.tooLarge -> doc.copy(expandedNotes = doc.expandedNotes + (path to "This diff is too large to show on the phone."))
                    else -> doc.copy(expandedHunks = doc.expandedHunks + (path to UnifiedDiff.parse(result.value.diff)))
                }
            }
        }
    }

    // ---- UI projection -----------------------------------------------------------------------

    private fun rootUi(m: FilesModel, write: Boolean, away: Boolean, folderless: Boolean): FilesUiState {
        val checkout = m.checkout
        val readOnly = if (!write || m.refusedWrites) FilesMapping.READ_ONLY else null
        if (checkout == null) {
            val phase = if (folderless) LoadPhase.NoFolder else LoadPhase.NoProject
            return FilesUiState(
                segment = m.segment,
                tree = TreeUiState(phase = phase),
                changes = ChangesUiState(phase = phase),
                readOnlyReason = readOnly,
                away = away,
            )
        }
        val folder = m.tree.folder ?: checkout.root
        val treePhase = when {
            m.tree.entries != null -> LoadPhase.Ready
            m.tree.error != null && !away -> LoadPhase.Failed(m.tree.error)
            else -> LoadPhase.Loading
        }
        val rows = FilesMapping.changeRows(checkout, m.git, m.changes.chosen)
        // Without the computer the page has its own words for this.
        val old = FilesMapping.stale(computer).takeIf { !away }
        return FilesUiState(
            projectName = checkout.name,
            segment = m.segment ?: FilesSegment.Files.takeIf { m.changes.error != null && !away },
            changeCount = rows.size,
            tree = TreeUiState(
                phase = treePhase,
                crumbs = FilesMapping.crumbs(checkout, folder),
                rows = FilesMapping.rows(checkout, m.tree.entries.orEmpty(), m.git, clock()),
                actions = m.tree.actions,
                renaming = m.tree.renaming,
                creating = m.tree.creating,
                confirmDelete = m.tree.confirmDelete,
                copiedPath = m.tree.copiedPath,
            ),
            changes = ChangesUiState(
                phase = when {
                    m.changes.loaded -> LoadPhase.Ready
                    m.changes.error != null && !away -> LoadPhase.Failed(m.changes.error)
                    else -> LoadPhase.Loading
                },
                branch = m.git.context?.branch,
                branchLine = FilesMapping.branchLine(m.git.context),
                rows = rows,
                message = m.changes.message,
                messageId = m.changes.messageId,
                action = FilesMapping.action(m.git.context, rows, m.changes.message, m.changes.hasRemote),
                busy = m.changes.busy,
                trouble = m.changes.trouble ?: old?.takeIf { m.changes.stale }?.let { GitTrouble(it) },
                branchSheet = m.changes.branchSheet,
            ),
            readOnlyReason = readOnly,
            away = away,
            notice = m.notice ?: old?.takeIf { m.tree.stale },
            toast = m.toast,
        )
    }

    private fun fileUi(m: FilesModel, doc: FileDoc, write: Boolean): FileViewUiState {
        val checkout = m.checkout
        val rel = checkout?.let { FilesMapping.relative(it.root, doc.path) } ?: doc.path
        val folder = checkout?.let { listOf(it.name, FilesMapping.parent(rel)).filter(String::isNotEmpty).joinToString("/") }.orEmpty()
        val git = checkout?.let { c ->
            val gitPath = FilesMapping.gitPath(FilesMapping.repoRoot(c, m.git), doc.path) ?: return@let null
            val mark = FilesMapping.mark(m.git, gitPath) ?: return@let null
            val entry = m.git.entries.firstOrNull { it.path == gitPath } ?: return@let null
            FileGitStrip(FilesMapping.changedStatus(entry.status), mark.added, mark.removed, staged = m.git.entries.none { it.path == gitPath && !it.staged })
        }
        return FileViewUiState(
            path = doc.path,
            name = FilesMapping.name(doc.path),
            folder = folder,
            body = doc.body,
            mode = doc.mode,
            wrap = doc.wrap,
            git = git,
            editor = doc.editor?.let { e ->
                EditorUi(
                    draft = e.draft,
                    save = e.save,
                    canUndo = e.past.isNotEmpty() && e.conflict == null,
                    canRedo = e.future.isNotEmpty() && e.conflict == null,
                    conflict = e.conflict?.let { c ->
                        val (theirs, theirsLine) = changeSummary(e.base, c.disk)
                        val (mine, mineLine) = changeSummary(e.base, e.draft)
                        ConflictUi(computer, theirs, theirsLine, mine, mineLine, c.resolving)
                    },
                    confirmLeave = e.confirmLeave,
                    error = e.error,
                )
            },
            readOnlyReason = if (!write || m.refusedWrites) FilesMapping.READ_ONLY else null,
            focusLine = doc.focusLine,
        )
    }

    private fun searchUi(m: FilesModel): FileSearchUiState {
        val s = m.search
        val git = m.git
        val repo = m.checkout?.let { FilesMapping.repoRoot(it, git) }
        val root = m.checkout?.root.orEmpty()
        fun matches(text: String) = if (s.matchCase) s.query in text else text.contains(s.query, ignoreCase = true)
        val files = s.names?.hits.orEmpty().filter { !it.isDirectory && (!s.matchCase || matches(FilesMapping.name(it.path))) }.map { hit ->
            val gitPath = repo?.let { FilesMapping.gitPath(it, FilesMapping.join(root, hit.path)) }
            val status = gitPath?.let { p -> git.entries.firstOrNull { it.path == p }?.status }?.let(FilesMapping::changedStatus)
            SearchFileHitUi(hit.path, FilesMapping.name(hit.path), FilesMapping.parent(hit.path), status)
        }
        val text = s.text?.files.orEmpty().mapNotNull { file ->
            val rel = FilesMapping.relative(root, file.path)
            val lines = file.matches.filter { matches(it.text) }.map { SearchLineUi(it.line, it.text) }
            if (lines.isEmpty()) null else SearchTextHitUi(rel, FilesMapping.name(rel), FilesMapping.parent(rel), lines)
        }
        return FileSearchUiState(
            query = s.query,
            filter = s.filter,
            matchCase = s.matchCase,
            searching = s.searching,
            files = files,
            text = text,
            matchCount = text.sumOf { it.lines.size },
            truncated = s.names?.truncated == true || s.text?.truncated == true,
            error = s.error,
        )
    }

    private fun historyUi(m: FilesModel): HistoryUiState {
        val h = m.history
        val now = clock()
        val all = h.commits
        val q = h.query.trim()
        val rows = all.orEmpty().filter { c ->
            q.isEmpty() || c.subject.contains(q, true) || c.author.contains(q, true) || c.hash.startsWith(q, true) || c.shortHash.startsWith(q, true)
        }.map { c ->
            val (labels, head) = FilesMapping.refs(c.refs)
            CommitRowUi(c.hash, c.shortHash, c.subject, c.author, FilesMapping.gitTime(c.date, now), labels, head)
        }
        val full = all != null && all.size >= h.limit
        return HistoryUiState(
            subtitle = listOfNotNull(m.checkout?.name, m.git.context?.branch).joinToString(" · ").ifEmpty { null },
            scope = h.scope,
            loading = h.loading && all == null,
            rows = rows,
            query = h.query,
            searching = h.searching,
            footer = if (full) "Showing the latest ${all!!.size}" else null,
            canLoadMore = full && h.limit < HISTORY_MAX,
            empty = when {
                all == null || all.isNotEmpty() || h.error != null -> null
                else -> "There are no commits to show yet. Make your first commit to see it here."
            },
            error = h.error,
        )
    }

    private fun commitUi(m: FilesModel, doc: CommitDoc): CommitUiState {
        val detail = doc.detail
        val log = m.history.commits?.firstOrNull { it.hash == doc.hash }
        val message = detail?.message.orEmpty()
        val subject = log?.subject ?: message.substringBefore('\n')
        val body = FilesMapping.commitBody(message)
        val files = detail?.files.orEmpty().map { f ->
            CommitFileUi(f.path, f.oldPath, FilesMapping.name(f.path), FilesMapping.parent(f.path), FilesMapping.commitStatus(f.status), f.added, f.removed)
        }
        val expanded = doc.expanded
        return CommitUiState(
            hash = doc.hash,
            shortHash = log?.shortHash ?: doc.hash.take(7),
            subtitle = listOfNotNull(m.checkout?.name, m.git.context?.branch).joinToString(" · ").ifEmpty { null },
            loading = detail == null && doc.error == null,
            subject = subject,
            body = body,
            author = log?.author ?: detail?.authorEmail?.substringBefore('@').orEmpty(),
            time = log?.let { FilesMapping.gitTime(it.date, clock()) }.orEmpty(),
            parent = detail?.parents?.firstOrNull(),
            files = files,
            filesTruncated = detail?.filesTruncated == true,
            added = files.sumOf { it.added ?: 0 },
            removed = files.sumOf { it.removed ?: 0 },
            expanded = expanded,
            expandedLines = expanded?.let { doc.expandedHunks[it]?.flatMap { h -> h.lines } },
            expandedNote = expanded?.let { doc.expandedNotes[it] },
            copied = doc.copied,
            error = doc.error,
        )
    }

    private companion object {
        const val SEARCH_DEBOUNCE_MS = 250L
    }
}
