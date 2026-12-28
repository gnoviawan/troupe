package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.github.GithubApi
import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubCloseReason
import dev.usetroupe.android.core.data.github.GithubItemDetail
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubMergeAction
import dev.usetroupe.android.core.data.github.GithubPrompts
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.core.data.github.GithubStateAction
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isReadOnly
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.design.againWithPhoneClock
import dev.usetroupe.android.feature.chat.github.CheckTone
import dev.usetroupe.android.feature.chat.github.GithubChecksBody
import dev.usetroupe.android.feature.chat.github.GithubChecksEvent
import dev.usetroupe.android.feature.chat.github.GithubChecksUiState
import dev.usetroupe.android.feature.chat.github.GithubComposerUi
import dev.usetroupe.android.feature.chat.github.GithubFailedCheckUi
import dev.usetroupe.android.feature.chat.github.GithubHandOff
import dev.usetroupe.android.feature.chat.github.GithubIssueUi
import dev.usetroupe.android.feature.chat.github.GithubItemBody
import dev.usetroupe.android.feature.chat.github.GithubItemEvent
import dev.usetroupe.android.feature.chat.github.GithubItemUiState
import dev.usetroupe.android.feature.chat.github.GithubLogUi
import dev.usetroupe.android.feature.chat.github.GithubMergeSheetUi
import dev.usetroupe.android.feature.chat.github.GithubMergeUi
import dev.usetroupe.android.feature.chat.github.GithubPrUi
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubHelp
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeEvent
import dev.usetroupe.android.feature.projects.github.GithubHomeUiState
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.session.SessionPort
import java.time.ZoneId
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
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
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * The GitHub tab: the active project's repository through the computer's `gh`
 * login. Every request goes through [dev.usetroupe.android.session.HostWorkspace.github], which
 * rides the host's `/ws` as `http.invoke`, so every route (LAN, tunnel, relay) serves this tab.
 * The host never streams GitHub changes, so lists read again on each visit and on pull to refresh.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class GithubViewModel(
    private val sessions: SessionPort,
    private val computerName: () -> String? = { null },
    private val clock: () -> Long = System::currentTimeMillis,
    private val zone: ZoneId = ZoneId.systemDefault(),
    private val locale: Locale = Locale.getDefault(),
) : ViewModel() {
    private val model = MutableStateFlow(GithubModel())
    private val shownModel = model.againWithPhoneClock()
    private var opened = false
    private var searching: Job? = null
    private var toastSeq = 0L

    /** Comments that are typed and not sent. They outlive the sheet and a look at another project. */
    private val drafts = HashMap<Pair<Checkout, ItemKey>, String>()

    private val _nav = MutableSharedFlow<GithubNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<GithubNav> = _nav.asSharedFlow()

    private val link: StateFlow<ScopeLink> = sessions.shownLink.map { it.inHeader(null, clock()).state }
        .stateIn(viewModelScope, SharingStarted.Eagerly, ScopeLink.Connecting)

    /** What this phone may do on the computer now. */
    private data class Rights(val write: Boolean, val link: ScopeLink)

    private val rights: Flow<Rights> = combine(sessions.links, sessions.activeHostId, link) { links, id, link ->
        Rights(ShellMapping.canWrite(id?.let { links[it] }), link)
    }.distinctUntilChanged()

    private fun away(rights: Rights): String? = AwayWords.over(rights.link, computer())

    /** Why nothing can be changed on GitHub, in words; null when it can. */
    private fun blocked(m: GithubModel, rights: Rights): String? =
        away(rights) ?: GithubMapping.READ_ONLY.takeIf { !rights.write || m.refusedWrites }

    /** A project is chosen, and the computer keeps no folder for it. */
    private val folderless: Flow<Boolean> = sessions.workspace.flatMapLatest { workspace ->
        workspace?.projects?.map { all -> all.projects.any { it.id == all.activeProjectId && it.path == null } } ?: flowOf(false)
    }.distinctUntilChanged()

    private val checkouts: Flow<Checkout?> = sessions.workspace.flatMapLatest { workspace ->
        workspace?.projects?.map { projects ->
            val project = projects.projects.firstOrNull { it.id == projects.activeProjectId }
            project?.path?.let { Checkout(workspace.hostId, project.id.value, project.name, it.trimEnd('/').ifEmpty { "/" }) }
        } ?: flowOf(null)
    }.distinctUntilChanged()

    val state: StateFlow<GithubHomeUiState> = combine(shownModel, rights, folderless, ::homeUi)
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), GithubHomeUiState())

    init {
        viewModelScope.launch {
            checkouts.collect { checkout ->
                val before = model.value
                if (checkout != before.checkout) {
                    model.value = GithubModel(checkout = checkout, method = before.method)
                    searching?.cancel()
                    if (checkout != null && opened) loadContext(refreshLists = false)
                    // A page that came back with the app was asked for before the project was known.
                    if (before.checkout == null) {
                        before.items.keys.forEach { loadItem(it, refresh = false) }
                        before.checks.keys.forEach { loadChecks(it, refresh = false) }
                    }
                }
            }
        }
        viewModelScope.launch {
            link.map(AwayWords::isAway).distinctUntilChanged().drop(1).filter { away -> !away }.collect { readAgain() }
        }
    }

    /** The computer is back: the lists, and the pages that could not be read without it. */
    private fun readAgain() {
        if (!opened) return
        open()
        model.value.items.filterValues { it.detail == null }.keys.forEach { loadItem(it, refresh = false) }
        model.value.checks.filterValues { it.checks == null }.keys.forEach { loadChecks(it, refresh = false) }
    }

    private fun isAway(): Boolean = AwayWords.isAway(link.value)

    private fun computer(): String = computerName() ?: "your computer"

    private fun toast(text: String, action: String? = null, error: Boolean = false) = ToastMessage(++toastSeq, text, action, error)

    private val api: GithubApi? get() = sessions.workspace.value?.github

    // ---- home --------------------------------------------------------------------------------

    /** The tab is on screen: check the login and read the lists, again on each visit. */
    fun open() {
        opened = true
        if (model.value.checkout == null) return
        when {
            model.value.repoReady -> loadLists(refresh = false, reread = true)
            // Back from the sign-in or from another project's folder: what the computer said before may be over.
            else -> loadContext(refreshLists = false, quiet = model.value.context != null)
        }
    }

    /** While the tab says what is missing it looks again every 15 s (`GithubPanel.tsx:34-35,95-100`). */
    fun poll() {
        if (model.value.checkout != null && !model.value.repoReady && !isAway()) loadContext(refreshLists = false, quiet = true)
    }

    fun onEvent(event: GithubHomeEvent) {
        when (event) {
            GithubHomeEvent.OpenProjects -> _nav.tryEmit(GithubNav.OpenProjects)
            is GithubHomeEvent.Segment -> {
                model.update { it.copy(segment = event.segment) }
                loadLists(refresh = false)
            }
            GithubHomeEvent.Refresh -> if (model.value.repoReady) loadLists(refresh = true) else loadContext(refreshLists = true)
            GithubHomeEvent.LoadLabels -> if (model.value.meta == null) loadMeta()
            is GithubHomeEvent.Pick -> {
                model.update { m -> m.copy(chips = pick(m, event.kind, event.id)) }
                loadLists(refresh = false)
            }
            is GithubHomeEvent.ToggleLabel -> {
                model.update { m ->
                    val labels = m.chips.labels.let { if (event.name in it) it - event.name else it + event.name }
                    m.copy(chips = m.chips.copy(labels = labels))
                }
                loadLists(refresh = false)
            }
            GithubHomeEvent.ClearFilters -> clearFilters()
            is GithubHomeEvent.Open -> {
                val row = event.row
                if (model.value.segment == GithubSegment.Checks) {
                    _nav.tryEmit(GithubNav.OpenChecks(row.number))
                } else {
                    _nav.tryEmit(GithubNav.OpenItem(row.kind, row.number))
                }
            }
            is GithubHomeEvent.Help -> help(event.help)
            GithubHomeEvent.OpenOnGithub -> repoUrl()?.let { _nav.tryEmit(GithubNav.OpenUrl(it)) }
            is GithubHomeEvent.SearchOpen -> {
                model.update { it.copy(searchOpen = event.open) }
                if (!event.open) search("", after = 0)
            }
            is GithubHomeEvent.Search -> search(event.query, after = SEARCH_AFTER_MS)
        }
    }

    /** The lists follow the typing when it rests, so a word is one question to GitHub and not one per letter. */
    private fun search(query: String, after: Long) {
        model.update { it.copy(search = query) }
        searching?.cancel()
        searching = viewModelScope.launch {
            delay(after)
            if (model.value.chips.search == query) return@launch
            model.update { it.copy(chips = it.chips.copy(search = query)) }
            loadLists(refresh = false)
        }
    }

    private fun clearFilters() {
        searching?.cancel()
        model.update { it.copy(chips = GithubChips(), search = "", searchOpen = false) }
        loadLists(refresh = false)
    }

    private fun help(help: GithubHelp) {
        when (help) {
            GithubHelp.ChooseProject, GithubHelp.OtherProject -> _nav.tryEmit(GithubNav.OpenProjects)
            GithubHelp.SignIn -> _nav.tryEmit(GithubNav.SignIn(GithubMapping.signInCommand(model.value.context?.auth)))
            GithubHelp.HowToInstall -> _nav.tryEmit(GithubNav.OpenUrl(INSTALL_URL))
            GithubHelp.CopyCommand -> _nav.tryEmit(GithubNav.Copy(GithubMapping.signInCommand(model.value.context?.auth)))
            GithubHelp.TryAgain -> if (model.value.repoReady) loadLists(refresh = true) else loadContext(refreshLists = true)
            GithubHelp.ClearFilters -> clearFilters()
            GithubHelp.OpenOnGithub -> repoUrl()?.let { _nav.tryEmit(GithubNav.OpenUrl(it)) }
        }
    }

    private fun pick(m: GithubModel, kind: GithubFilterKind, id: String): GithubChips = when (kind) {
        GithubFilterKind.State -> {
            val state = GithubStateFilter.entries.firstOrNull { it.wire == id } ?: GithubStateFilter.Open
            if (m.segment == GithubSegment.Issues) m.chips.copy(issueState = state) else m.chips.copy(prState = state)
        }
        GithubFilterKind.Assignee -> m.chips.copy(
            assignee = when (id) {
                "me" -> GithubAssignee.Me
                "unassigned" -> GithubAssignee.Unassigned
                else -> GithubAssignee.Anyone
            },
        )
        GithubFilterKind.Label -> m.chips
    }

    private fun repoUrl(): String? = (model.value.context?.repo as? GithubRepo.Resolved)?.origin?.webUrl

    /**
     * What the computer says about GitHub here, then the lists. [afterLists] is the question that lists which
     * failed ask back: it does not read them again, since a login the computer still believes in would go round for ever.
     */
    private fun loadContext(refreshLists: Boolean, quiet: Boolean = false, afterLists: Boolean = false) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        if (!quiet) model.update { it.copy(checking = true) }
        viewModelScope.launch {
            val result = api.context(checkout.root)
            model.update { m ->
                if (m.checkout != checkout) return@update m
                when (result) {
                    is WorkspaceResult.Ok -> m.copy(context = result.value, contextError = null, checking = false)
                    is WorkspaceResult.Failed -> if (quiet && m.context != null) m.copy(checking = false) else m.copy(contextError = result, checking = false)
                }
            }
            if (model.value.repoReady && !afterLists) loadLists(refresh = refreshLists, reread = true)
        }
    }

    /**
     * The lists the screen shows now. A filter change reads only what is missing; a visit ([reread]) reads
     * them again through the host's cache, and [refresh] skips that cache.
     */
    private fun loadLists(refresh: Boolean, reread: Boolean = refresh) {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api ?: return
        if (!m.repoReady) return
        val wanted = GithubMapping.queries(m.segment, m.chips).map { it.filter }
        val toLoad = if (reread) wanted else wanted.filter { m.lists[it]?.list == null || m.lists[it]?.error != null }
        if (toLoad.isEmpty()) return
        model.update { s ->
            s.copy(
                refreshing = refresh,
                lists = s.lists + toLoad.associateWith { (s.lists[it] ?: ListDoc()).copy(loading = true) },
            )
        }
        // Several lists fail together when the login is gone, and one of them asks.
        var asked = false
        toLoad.forEach { filter ->
            viewModelScope.launch {
                val result = api.items(checkout.root, filter, refresh)
                model.update { s ->
                    if (s.checkout != checkout) return@update s
                    val doc = s.lists[filter] ?: ListDoc()
                    val next = when (result) {
                        is WorkspaceResult.Ok -> ListDoc(list = result.value)
                        is WorkspaceResult.Failed -> doc.copy(error = result, loading = false)
                    }
                    val lists = s.lists + (filter to next)
                    s.copy(lists = lists, refreshing = s.refreshing && lists.values.any { it.loading })
                }
                if (result is WorkspaceResult.Failed && GithubMapping.isWithoutGithub(result) && !asked) {
                    asked = true
                    loadContext(refreshLists = false, quiet = true, afterLists = true)
                }
            }
        }
    }

    private fun loadMeta() {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        model.update { it.copy(metaError = null) }
        viewModelScope.launch {
            val result = api.repoMeta(checkout.root)
            model.update { m ->
                if (m.checkout != checkout) return@update m
                when (result) {
                    is WorkspaceResult.Ok -> m.copy(meta = result.value, metaError = null)
                    is WorkspaceResult.Failed -> m.copy(metaError = GithubMapping.failure(result))
                }
            }
        }
    }

    private fun homeUi(m: GithubModel, rights: Rights, folderless: Boolean): GithubHomeUiState {
        val now = clock()
        val away = away(rights)
        if (m.checkout == null) {
            val note = if (folderless) {
                GithubHomeBody.Note("This project has no folder on ${computer()}.", GithubHelp.OtherProject)
            } else {
                GithubHomeBody.Note("Choose a project to see its pull requests and issues.", GithubHelp.ChooseProject)
            }
            return GithubHomeUiState(body = note)
        }
        val nothingRead = GithubHomeBody.Note(AwayWords.instead("Pull requests and issues", computer()))
        val context = m.context
        val repo = (context?.repo as? GithubRepo.Resolved)?.origin?.slug
        if (!m.repoReady) {
            val setup = context?.let { GithubMapping.setup(it.auth, it.repo is GithubRepo.NotGithub, computer(), rights.write) }
            val body = when {
                away != null -> nothingRead
                m.checking -> GithubHomeBody.Loading
                setup != null -> setup
                m.contextError != null -> GithubMapping.failed(m.contextError, computer())
                else -> GithubHomeBody.Loading
            }
            return GithubHomeUiState(body = body, repo = repo, setup = setup != null)
        }
        val queries = GithubMapping.queries(m.segment, m.chips)
        val docs = queries.associate { it.role to m.lists[it.filter] }
        val loaded = docs.mapNotNull { (role, doc) -> doc?.list?.let { role to it.items } }.toMap()
        val sections = GithubMapping.sections(m.segment, loaded, { GithubMapping.time(it, now, zone, locale) }, now)
        val firstError = docs.values.firstNotNullOfOrNull { it?.error }
        val body = when {
            sections == null && away != null -> nothingRead
            sections == null && firstError != null && docs.values.none { it?.loading == true } -> GithubMapping.failed(firstError, computer())
            sections == null -> GithubHomeBody.Loading
            sections.isEmpty() -> GithubMapping.empty(m.segment, m.chips)
            else -> GithubHomeBody.Items(sections)
        }
        val primary = docs[queries.first().role]
        val stale = primary?.error?.let { error -> primary.list?.let { GithubMapping.stale(error, it.fetchedAt, now) } }
        return GithubHomeUiState(
            body = body,
            repo = repo,
            segment = m.segment,
            listing = true,
            filters = GithubMapping.filters(m.segment, m.chips, m.meta, m.metaError),
            filterLine = GithubMapping.filterLine(m.segment, m.chips),
            refreshing = m.refreshing,
            notice = stale ?: context?.auth?.let(GithubMapping::loginNotice),
            away = away.takeIf { sections != null },
            searchOpen = m.searchOpen,
            search = m.search,
        )
    }

    // ---- item --------------------------------------------------------------------------------

    fun item(kind: GithubItemKind, number: Long): Flow<GithubItemUiState> {
        val key = ItemKey(kind, number)
        if (model.value.items[key]?.detail == null) {
            model.update { it.copy(items = it.items + (key to (it.items[key] ?: ItemDoc()))) }
            loadItem(key, refresh = false)
            if (kind == GithubItemKind.Pr) loadChecks(number, refresh = false)
        }
        return combine(shownModel, rights) { m, rights -> itemUi(m, key, rights) }.distinctUntilChanged()
    }

    private fun loadItem(key: ItemKey, refresh: Boolean) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        updateItem(key) { it.copy(loading = true, error = if (it.detail == null) null else it.error) }
        viewModelScope.launch {
            val result = api.item(checkout.root, key.kind, key.number, refresh)
            if (model.value.checkout != checkout) return@launch
            updateItem(key) {
                when (result) {
                    is WorkspaceResult.Ok -> it.copy(detail = result.value, error = null, loading = false)
                    is WorkspaceResult.Failed -> it.copy(error = GithubMapping.failure(result), loading = false)
                }
            }
        }
    }

    fun onItem(kind: GithubItemKind, number: Long, event: GithubItemEvent) {
        val key = ItemKey(kind, number)
        val doc = model.value.items[key] ?: ItemDoc()
        when (event) {
            GithubItemEvent.Back -> _nav.tryEmit(GithubNav.Back)
            GithubItemEvent.Refresh -> {
                loadItem(key, refresh = true)
                if (kind == GithubItemKind.Pr) loadChecks(number, refresh = true)
            }
            GithubItemEvent.OpenChecks -> _nav.tryEmit(GithubNav.OpenChecks(number))
            is GithubItemEvent.MergeSheet -> updateItem(key) { it.copy(mergeSheet = event.open) }
            is GithubItemEvent.PickMethod -> model.update { it.copy(method = event.method) }
            GithubItemEvent.Merge -> merge(key, GithubMergeAction.Merge(model.value.method), "Merge requested on GitHub")
            is GithubItemEvent.AutoMerge -> merge(
                key,
                if (event.on) GithubMergeAction.EnableAutoMerge(model.value.method) else GithubMergeAction.DisableAutoMerge,
                if (event.on) "Auto-merge enabled" else "Auto-merge disabled",
            )
            is GithubItemEvent.Composer -> composer(key, event.open)
            is GithubItemEvent.Draft -> {
                model.value.checkout?.let { drafts[it to key] = event.text }
                updateItem(key) { it.copy(composer = (it.composer ?: GithubComposerUi()).copy(draft = event.text, error = null)) }
            }
            GithubItemEvent.SendComment -> sendComment(key)
            GithubItemEvent.ToggleState -> {
                val open = doc.detail?.item?.state == GithubItemState.Open || doc.detail?.item?.state == GithubItemState.Draft
                setState(key, if (open) GithubStateAction.Close(GithubCloseReason.Completed) else GithubStateAction.Reopen)
            }
            GithubItemEvent.CloseNotPlanned -> setState(key, GithubStateAction.Close(GithubCloseReason.NotPlanned))
            GithubItemEvent.Undo -> doc.undo?.let { setState(key, it, undoable = false) }
            GithubItemEvent.DismissToast -> updateItem(key) { it.copy(toast = null) }
            is GithubItemEvent.HandOffSheet -> updateItem(key) { it.copy(handOffs = event.open) }
            is GithubItemEvent.HandOff -> {
                updateItem(key) { it.copy(handOffs = false) }
                handOff(key, event.handOff)
            }
            GithubItemEvent.OpenOnGithub -> doc.detail?.item?.url?.takeIf { it.isNotBlank() }?.let { _nav.tryEmit(GithubNav.OpenUrl(it)) }
            GithubItemEvent.CopyLink -> doc.detail?.item?.url?.takeIf { it.isNotBlank() }?.let {
                _nav.tryEmit(GithubNav.Copy(it))
                updateItem(key) { d -> d.copy(toast = toast("Link copied")) }
            }
        }
    }

    /** A pull on the sheet closes it and keeps the text; while a comment is on its way the sheet stays. */
    private fun composer(key: ItemKey, open: Boolean) {
        val checkout = model.value.checkout ?: return
        updateItem(key) { doc ->
            when {
                doc.composer?.sending == true -> doc
                open -> doc.copy(composer = doc.composer ?: GithubComposerUi(draft = drafts[checkout to key].orEmpty()))
                else -> doc.copy(composer = null)
            }
        }
    }

    private fun merge(key: ItemKey, action: GithubMergeAction, done: String) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        if (model.value.items[key]?.merging == true) return
        updateItem(key) { it.copy(merging = true) }
        viewModelScope.launch {
            val result = api.merge(checkout.root, key.number, action)
            if (model.value.checkout != checkout) return@launch
            val said = when (result) {
                is WorkspaceResult.Ok -> toast(done)
                is WorkspaceResult.Failed -> {
                    val refused = if (action is GithubMergeAction.Merge) "GitHub refused the merge" else "GitHub did not change it"
                    toast(writeFailure(result, refused), error = true)
                }
            }
            // The toast lies under the sheet, so a refusal closes it too.
            updateItem(key) { it.copy(merging = false, mergeSheet = false, toast = said) }
            readAfterWrite(key, result)
        }
    }

    private fun sendComment(key: ItemKey) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        val composer = model.value.items[key]?.composer ?: return
        val draft = composer.draft.trim()
        if (draft.isEmpty() || composer.sending) return
        updateItem(key) { it.copy(composer = it.composer?.copy(sending = true, error = null)) }
        viewModelScope.launch {
            val result = api.comment(checkout.root, key.kind, key.number, draft)
            if (result is WorkspaceResult.Ok) drafts.remove(checkout to key)
            if (model.value.checkout != checkout) return@launch
            val refused = (result as? WorkspaceResult.Failed)?.let { if (refuses(it)) GithubMapping.READ_ONLY else GithubMapping.commentFailure(it) }
            updateItem(key) { doc ->
                when (result) {
                    is WorkspaceResult.Ok -> doc.copy(
                        composer = null,
                        detail = doc.detail?.let { d -> d.copy(comments = d.comments + result.value, item = d.item.copy(commentCount = d.item.commentCount + 1)) },
                    )
                    is WorkspaceResult.Failed -> doc.copy(
                        composer = doc.composer?.copy(sending = false, error = refused),
                    )
                }
            }
        }
    }

    private fun setState(key: ItemKey, action: GithubStateAction, undoable: Boolean = true) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        if (model.value.items[key]?.stateBusy == true) return
        updateItem(key) { it.copy(stateBusy = true, toast = null, undo = null) }
        viewModelScope.launch {
            val result = api.setState(checkout.root, key.kind, key.number, action)
            if (model.value.checkout != checkout) return@launch
            val noun = if (key.kind == GithubItemKind.Pr) "Pull request" else "Issue"
            val said = when {
                result is WorkspaceResult.Failed -> toast(writeFailure(result, "GitHub did not change it"), error = true)
                action is GithubStateAction.Close -> toast("$noun closed", action = if (undoable) "Undo" else null)
                else -> toast("$noun reopened")
            }
            updateItem(key) {
                when (result) {
                    is WorkspaceResult.Ok -> when (action) {
                        is GithubStateAction.Close -> it.copy(
                            stateBusy = false,
                            toast = said,
                            undo = if (undoable) GithubStateAction.Reopen else null,
                            detail = it.detail?.let { d -> d.copy(item = d.item.copy(state = GithubItemState.Closed), stateReason = action.reason) },
                        )
                        GithubStateAction.Reopen -> it.copy(
                            stateBusy = false,
                            toast = said,
                            detail = it.detail?.let { d -> d.copy(item = d.item.copy(state = GithubItemState.Open), stateReason = null) },
                        )
                    }
                    is WorkspaceResult.Failed -> it.copy(stateBusy = false, toast = said)
                }
            }
            readAfterWrite(key, result)
        }
    }

    /** A write that went through, or that nobody answered, may have changed the page and the lists. */
    private fun readAfterWrite(key: ItemKey, result: WorkspaceResult<Unit>) {
        if (result is WorkspaceResult.Failed && !GithubMapping.isUnanswered(result)) return
        loadItem(key, refresh = true)
        loadLists(refresh = true)
    }

    private fun writeFailure(failed: WorkspaceResult.Failed, lead: String): String {
        if (refuses(failed)) return GithubMapping.READ_ONLY
        return GithubMapping.writeFailure(failed, lead)
    }

    private fun refuses(failed: WorkspaceResult.Failed): Boolean = failed.isReadOnly().also { refused ->
        if (refused) model.update { it.copy(refusedWrites = true) }
    }

    private fun handOff(key: ItemKey, handOff: GithubHandOff) {
        val m = model.value
        val checkout = m.checkout ?: return
        val detail = m.items[key]?.detail ?: return
        val draft = when (handOff) {
            GithubHandOff.StartWorking -> GithubPrompts.startWorking(detail)
            GithubHandOff.Ask -> GithubPrompts.ask(key.kind)
            GithubHandOff.Review -> GithubPrompts.review(detail)
            GithubHandOff.FixChecks -> fixDraft(key.number) ?: return
        }
        _nav.tryEmit(GithubNav.HandOff(checkout.projectId, draft))
    }

    private fun fixDraft(number: Long): String? {
        val m = model.value
        val checks = m.checks[number]?.checks ?: return null
        val detail = m.items[ItemKey(GithubItemKind.Pr, number)]?.detail
        val repo = detail?.repo ?: (m.context?.repo as? GithubRepo.Resolved)?.origin ?: return null
        val logs = m.checks[number]?.logs.orEmpty().mapNotNull { (id, doc) -> doc.log?.let { id to it } }.toMap()
        return GithubPrompts.fixChecks(repo, number, detail?.pr?.headRef.orEmpty(), checks, logs)
    }

    private fun itemUi(m: GithubModel, key: ItemKey, rights: Rights): GithubItemUiState {
        val now = clock()
        val doc = m.items[key] ?: ItemDoc()
        val detail = doc.detail
        val away = away(rights)
        val blocked = blocked(m, rights)
        val canWrite = blocked == null
        val title = "${if (key.kind == GithubItemKind.Pr) "Pull request" else "Issue"} #${key.number}"
        val body = when {
            detail == null && away != null -> GithubItemBody.Failed(AwayWords.instead(title, computer(), one = true), retry = false)
            detail == null && doc.error != null -> GithubItemBody.Failed(doc.error)
            detail == null -> GithubItemBody.Loading
            key.kind == GithubItemKind.Pr -> GithubItemBody.Pr(prUi(m, detail, doc, canWrite, now))
            else -> GithubItemBody.Issue(
                GithubIssueUi(
                    header = GithubMapping.header(detail, now),
                    body = detail.body,
                    comments = GithubMapping.comments(detail.comments, now),
                    stateAction = if (detail.item.state == GithubItemState.Open) "Close issue" else "Reopen issue",
                    stateBusy = doc.stateBusy,
                ),
            )
        }
        val pr = detail?.pr
        val handOffs = when (key.kind) {
            GithubItemKind.Issue -> listOf(GithubHandOff.StartWorking, GithubHandOff.Ask)
            GithubItemKind.Pr -> listOfNotNull(
                GithubHandOff.Review,
                GithubHandOff.Ask,
                GithubHandOff.FixChecks.takeIf { m.checks[key.number]?.checks?.checks?.any { it.status == GithubCheckStatus.Failure } == true },
            )
        }
        return GithubItemUiState(
            kind = key.kind,
            number = key.number,
            title = title,
            repo = detail?.repo?.slug ?: (m.context?.repo as? GithubRepo.Resolved)?.origin?.slug,
            body = body,
            refreshing = doc.loading && detail != null,
            blocked = blocked.takeIf { detail != null },
            canHandOff = rights.write && away == null,
            mergeSheet = if (doc.mergeSheet && detail != null && pr != null) {
                GithubMergeSheetUi(
                    title = "Merge #${key.number} into ${pr.baseRef}",
                    options = GithubMapping.mergeOptions(m.method, pr.baseRef),
                    button = GithubMapping.methodLabel(m.method),
                    enabled = canWrite && GithubMapping.canMerge(pr) && !doc.merging,
                    busy = doc.merging,
                )
            } else {
                null
            },
            composer = doc.composer,
            handOffs = if (doc.handOffs) handOffs else null,
            toast = doc.toast,
        )
    }

    private fun prUi(m: GithubModel, detail: GithubItemDetail, doc: ItemDoc, canWrite: Boolean, now: Long): GithubPrUi {
        val pr = detail.pr
        val checks = m.checks[detail.item.number]?.checks
        val open = detail.item.state == GithubItemState.Open
        return GithubPrUi(
            header = GithubMapping.header(detail, now),
            headRef = oneLine(pr?.headRef.orEmpty()),
            baseRef = oneLine(pr?.baseRef.orEmpty()),
            changes = pr?.let(GithubMapping::changes),
            checks = GithubMapping.checksRow(checks, detail.item.checks),
            mergeReason = if (pr != null && (open || detail.item.state == GithubItemState.Draft)) GithubMapping.mergeReason(detail.item.state, pr, checks) else null,
            merge = if (pr != null && open) {
                GithubMergeUi(
                    method = m.method,
                    label = GithubMapping.methodLabel(m.method),
                    enabled = canWrite && GithubMapping.canMerge(pr) && !doc.merging,
                    autoMerge = pr.autoMergeEnabled,
                    autoMergeEnabled = canWrite && !doc.merging,
                    busy = doc.merging,
                )
            } else {
                null
            },
            body = detail.body,
            comments = GithubMapping.comments(detail.comments, now),
        )
    }

    private fun updateItem(key: ItemKey, change: (ItemDoc) -> ItemDoc) {
        model.update { m -> m.copy(items = m.items + (key to change(m.items[key] ?: ItemDoc()))) }
    }

    // ---- checks ------------------------------------------------------------------------------

    fun checks(number: Long): Flow<GithubChecksUiState> {
        if (model.value.checks[number]?.checks == null) loadChecks(number, refresh = false)
        // Ask to fix names the PR's head branch, which only the item carries.
        val pr = ItemKey(GithubItemKind.Pr, number)
        if (model.value.items[pr]?.detail == null) loadItem(pr, refresh = false)
        return combine(model, rights) { m, rights -> checksUi(m, number, rights) }.distinctUntilChanged()
    }

    private fun loadChecks(number: Long, refresh: Boolean) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        updateChecks(number) { it.copy(loading = true) }
        viewModelScope.launch {
            val result = api.checks(checkout.root, number, refresh)
            if (model.value.checkout != checkout) return@launch
            updateChecks(number) {
                when (result) {
                    is WorkspaceResult.Ok -> it.copy(checks = result.value, error = null, loading = false)
                    is WorkspaceResult.Failed -> it.copy(error = GithubMapping.failure(result), loading = false)
                }
            }
            if (result is WorkspaceResult.Ok) {
                result.value.checks.filter { it.status == GithubCheckStatus.Failure }.mapNotNull { it.jobId }.take(MAX_LOGS)
                    .forEach { loadLog(number, it, refresh) }
            }
        }
    }

    private fun loadLog(number: Long, jobId: Long, refresh: Boolean) {
        if (!refresh && model.value.checks[number]?.logs?.get(jobId)?.log != null) return
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        viewModelScope.launch {
            val result = api.checkLog(checkout.root, jobId)
            if (model.value.checkout != checkout) return@launch
            updateChecks(number) {
                val doc = when (result) {
                    is WorkspaceResult.Ok -> LogDoc(log = result.value)
                    is WorkspaceResult.Failed -> LogDoc(error = "Couldn't load the log: ${GithubMapping.failure(result)}")
                }
                it.copy(logs = it.logs + (jobId to doc))
            }
        }
    }

    fun onChecks(number: Long, event: GithubChecksEvent) {
        val doc = model.value.checks[number] ?: ChecksDoc()
        when (event) {
            GithubChecksEvent.Back -> _nav.tryEmit(GithubNav.Back)
            GithubChecksEvent.Refresh -> loadChecks(number, refresh = true)
            GithubChecksEvent.ToggleOthers -> updateChecks(number) { it.copy(othersExpanded = !it.othersExpanded) }
            is GithubChecksEvent.CopyLog -> {
                val check = doc.checks?.checks?.firstOrNull { it.name == event.name }
                val log = check?.jobId?.let { doc.logs[it]?.log }
                if (log != null) {
                    _nav.tryEmit(GithubNav.Copy(log.tail))
                    updateChecks(number) { it.copy(copied = event.name) }
                }
            }
            GithubChecksEvent.AskToFix -> {
                val checkout = model.value.checkout ?: return
                fixDraft(number)?.let { _nav.tryEmit(GithubNav.HandOff(checkout.projectId, it)) }
            }
            is GithubChecksEvent.OpenUrl -> _nav.tryEmit(GithubNav.OpenUrl(event.url))
        }
    }

    private fun checksUi(m: GithubModel, number: Long, rights: Rights): GithubChecksUiState {
        val away = away(rights)
        val doc = m.checks[number] ?: ChecksDoc()
        val checks = doc.checks
        val failed = checks?.checks.orEmpty().filter { it.status == GithubCheckStatus.Failure }
        val one = failed.singleOrNull()
        val body = when {
            checks == null && away != null -> GithubChecksBody.Failed(AwayWords.instead("The checks", computer()), retry = false)
            checks == null && doc.error != null -> GithubChecksBody.Failed(doc.error)
            checks == null -> GithubChecksBody.Loading
            checks.checks.isEmpty() -> GithubChecksBody.Ready(emptyList(), null, empty = "This pull request has no checks.")
            else -> GithubChecksBody.Ready(
                failed = failed.map { check ->
                    val log = check.jobId?.let { doc.logs[it] }
                    GithubFailedCheckUi(
                        name = check.name,
                        workflow = check.workflow,
                        log = when {
                            check.jobId == null -> GithubLogUi.None
                            log?.log != null -> GithubLogUi.Ready(GithubMapping.logLines(log.log), log.log.truncated)
                            log?.error != null -> GithubLogUi.Failed(log.error)
                            else -> GithubLogUi.Loading
                        },
                        url = check.detailsUrl,
                        copied = doc.copied == check.name,
                    )
                },
                others = GithubMapping.others(checks.checks, doc.othersExpanded),
            )
        }
        return GithubChecksUiState(
            number = number,
            title = one?.name ?: "Checks",
            subtitle = when {
                one != null -> listOfNotNull("Failed", one.workflow, "#$number").joinToString(" · ")
                failed.size > 1 -> "#$number · ${failed.size} failed"
                else -> "#$number"
            },
            subtitleTone = if (one != null) CheckTone.Failed else null,
            body = body,
            refreshing = doc.loading && checks != null,
            url = failed.firstNotNullOfOrNull { it.detailsUrl },
            canHandOff = failed.isNotEmpty() && rights.write && away == null,
            away = away.takeIf { checks != null },
        )
    }

    private fun updateChecks(number: Long, change: (ChecksDoc) -> ChecksDoc) {
        model.update { m -> m.copy(checks = m.checks + (number to change(m.checks[number] ?: ChecksDoc()))) }
    }

    private companion object {
        /** Most failed job logs read for one PR, as the web client's Fix CI (`fix-ci.ts` FIX_CI_MAX_LOGS). */
        const val MAX_LOGS = 5
        const val SEARCH_AFTER_MS = 300L
        const val INSTALL_URL = "https://cli.github.com"
    }
}
