package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.github.GithubApi
import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheckLog
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubChecks
import dev.usetroupe.android.core.data.github.GithubCloseReason
import dev.usetroupe.android.core.data.github.GithubCodes
import dev.usetroupe.android.core.data.github.GithubContext
import dev.usetroupe.android.core.data.github.GithubItemDetail
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubList
import dev.usetroupe.android.core.data.github.GithubListFilter
import dev.usetroupe.android.core.data.github.GithubMergeAction
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.data.github.GithubPrompts
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.core.data.github.GithubRepoMeta
import dev.usetroupe.android.core.data.github.GithubStateAction
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isReadOnly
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
import dev.usetroupe.android.feature.chat.github.GithubToastUi
import dev.usetroupe.android.feature.chat.github.CheckTone
import dev.usetroupe.android.feature.projects.github.GithubChipUi
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubFilterSheet
import dev.usetroupe.android.feature.projects.github.GithubFiltersUi
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeEvent
import dev.usetroupe.android.feature.projects.github.GithubHomeUiState
import dev.usetroupe.android.feature.projects.github.GithubPick
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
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
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Where the GitHub tab sends the app. */
sealed interface GithubNav {
    data class OpenItem(val kind: GithubItemKind, val number: Long) : GithubNav

    data class OpenChecks(val number: Long) : GithubNav

    data object OpenProjects : GithubNav

    data object Back : GithubNav

    data class Copy(val text: String) : GithubNav

    data class OpenUrl(val url: String) : GithubNav

    /** A new chat in the project with [draft] as its editable first message. */
    data class HandOff(val projectId: String, val draft: String) : GithubNav
}

internal data class ListDoc(val list: GithubList? = null, val error: WorkspaceResult.Failed? = null, val loading: Boolean = false)

internal data class ItemKey(val kind: GithubItemKind, val number: Long)

internal data class ItemDoc(
    val detail: GithubItemDetail? = null,
    val error: String? = null,
    val loading: Boolean = false,
    val mergeSheet: Boolean = false,
    val merging: Boolean = false,
    val composer: GithubComposerUi? = null,
    val handOffs: Boolean = false,
    val stateBusy: Boolean = false,
    val toast: GithubToastUi? = null,
    /** What Undo sends: the opposite of the last close. */
    val undo: GithubStateAction? = null,
)

internal data class LogDoc(val log: GithubCheckLog? = null, val error: String? = null)

internal data class ChecksDoc(
    val checks: GithubChecks? = null,
    val error: String? = null,
    val loading: Boolean = false,
    val logs: Map<Long, LogDoc> = emptyMap(),
    val othersExpanded: Boolean = false,
    val copied: String? = null,
)

/** Everything the GitHub tab holds for one checkout. A new checkout starts a new model. */
internal data class GithubModel(
    val checkout: Checkout? = null,
    val context: GithubContext? = null,
    val contextError: WorkspaceResult.Failed? = null,
    val checking: Boolean = false,
    val segment: GithubSegment = GithubSegment.Pulls,
    val chips: GithubChips = GithubChips(),
    val searchOpen: Boolean = false,
    val lists: Map<GithubListFilter, ListDoc> = emptyMap(),
    val refreshing: Boolean = false,
    val sheet: GithubFilterKind? = null,
    val meta: GithubRepoMeta? = null,
    val metaError: String? = null,
    val copiedCommand: Boolean = false,
    val items: Map<ItemKey, ItemDoc> = emptyMap(),
    val checks: Map<Long, ChecksDoc> = emptyMap(),
    val method: GithubMergeMethod = GithubMergeMethod.Squash,
    val refusedWrites: Boolean = false,
) {
    val repoReady: Boolean
        get() = context != null && context.auth is GithubAuth.Connected && context.repo is GithubRepo.Resolved
}

/**
 * The GitHub tab (mockups `g-*`): the active project's repository through the computer's `gh`
 * login. Every request goes through [dev.usetroupe.android.session.HostWorkspace.github], which
 * rides the host's `/ws` as `http.invoke`, so every route (LAN, tunnel, relay) serves this tab.
 * The host never streams GitHub changes, so lists read again on each visit and on pull to refresh.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class GithubViewModel(
    private val sessions: SessionPort,
    private val computerName: () -> String? = { null },
    private val clock: () -> Long = System::currentTimeMillis,
) : ViewModel() {
    private val model = MutableStateFlow(GithubModel())
    private var opened = false

    private val _nav = MutableSharedFlow<GithubNav>(extraBufferCapacity = 8, onBufferOverflow = BufferOverflow.DROP_OLDEST)
    val nav: SharedFlow<GithubNav> = _nav.asSharedFlow()

    private val writable: Flow<Boolean> = combine(sessions.links, sessions.activeHostId) { links, id ->
        ShellMapping.canWrite(id?.let { links[it] })
    }

    private val checkouts: Flow<Checkout?> = sessions.workspace.flatMapLatest { workspace ->
        workspace?.projects?.map { projects ->
            val project = projects.projects.firstOrNull { it.id == projects.activeProjectId }
            project?.path?.let { Checkout(workspace.hostId, project.id.value, project.name, it.trimEnd('/').ifEmpty { "/" }) }
        } ?: flowOf(null)
    }.distinctUntilChanged()

    val state: StateFlow<GithubHomeUiState> = model.map { homeUi(it) }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), GithubHomeUiState())

    init {
        viewModelScope.launch {
            checkouts.collect { checkout ->
                if (checkout != model.value.checkout) {
                    model.value = GithubModel(checkout = checkout, method = model.value.method)
                    if (checkout != null && opened) loadContext(refreshLists = false)
                }
            }
        }
    }

    private val api: GithubApi? get() = sessions.workspace.value?.github

    // ---- home --------------------------------------------------------------------------------

    /** The tab is on screen: check the login and read the lists, again on each visit. */
    fun open() {
        opened = true
        if (model.value.checkout == null) return
        if (model.value.context == null) loadContext(refreshLists = false) else loadLists(refresh = false, reread = true)
    }

    /** The setup card's 15 s re-check (`GithubPanel.tsx:34-35,95-100`). */
    fun poll() {
        if (model.value.checkout != null && !model.value.repoReady) loadContext(refreshLists = false, quiet = true)
    }

    fun onEvent(event: GithubHomeEvent) {
        when (event) {
            GithubHomeEvent.OpenProjects -> _nav.tryEmit(GithubNav.OpenProjects)
            is GithubHomeEvent.Segment -> {
                model.update { it.copy(segment = event.segment) }
                loadLists(refresh = false)
            }
            GithubHomeEvent.Refresh -> if (model.value.repoReady) loadLists(refresh = true) else loadContext(refreshLists = true)
            is GithubHomeEvent.OpenSheet -> {
                model.update { it.copy(sheet = event.kind) }
                if (event.kind == GithubFilterKind.Label && model.value.meta == null) loadMeta()
            }
            GithubHomeEvent.CloseSheet -> model.update { it.copy(sheet = null) }
            is GithubHomeEvent.Pick -> {
                model.update { m -> m.copy(sheet = null, chips = pick(m, event.kind, event.id)) }
                loadLists(refresh = false)
            }
            is GithubHomeEvent.ToggleLabel -> {
                model.update { m ->
                    val labels = m.chips.labels.let { if (event.name in it) it - event.name else it + event.name }
                    m.copy(chips = m.chips.copy(labels = labels))
                }
                loadLists(refresh = false)
            }
            GithubHomeEvent.ClearLabels -> {
                model.update { it.copy(chips = it.chips.copy(labels = emptySet())) }
                loadLists(refresh = false)
            }
            is GithubHomeEvent.Open -> {
                val row = event.row
                if (model.value.segment == GithubSegment.Checks) {
                    _nav.tryEmit(GithubNav.OpenChecks(row.number))
                } else {
                    _nav.tryEmit(GithubNav.OpenItem(row.kind, row.number))
                }
            }
            GithubHomeEvent.CheckAgain -> loadContext(refreshLists = true)
            is GithubHomeEvent.CopyCommand -> {
                model.update { it.copy(copiedCommand = true) }
                _nav.tryEmit(GithubNav.Copy(event.command))
            }
            GithubHomeEvent.OpenOnGithub -> repoUrl()?.let { _nav.tryEmit(GithubNav.OpenUrl(it)) }
            is GithubHomeEvent.SearchOpen -> {
                val clear = !event.open && model.value.chips.search.isNotEmpty()
                model.update { it.copy(searchOpen = event.open, chips = if (event.open) it.chips else it.chips.copy(search = "")) }
                if (clear) loadLists(refresh = false)
            }
            is GithubHomeEvent.Search -> {
                model.update { it.copy(chips = it.chips.copy(search = event.query)) }
                loadLists(refresh = false)
            }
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

    private fun loadContext(refreshLists: Boolean, quiet: Boolean = false) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        if (!quiet) model.update { it.copy(checking = true) }
        viewModelScope.launch {
            val result = api.context(checkout.root)
            model.update { m ->
                if (m.checkout != checkout) return@update m
                when (result) {
                    is WorkspaceResult.Ok -> m.copy(context = result.value, contextError = null, checking = false, copiedCommand = false)
                    is WorkspaceResult.Failed -> if (quiet && m.context != null) m.copy(checking = false) else m.copy(contextError = result, checking = false)
                }
            }
            if (model.value.repoReady) loadLists(refresh = refreshLists, reread = true)
        }
    }

    /**
     * The lists the screen shows now, plus the open PRs and issues behind the segment counts. A
     * filter change reads only what is missing; a visit ([reread]) reads them again through the
     * host's cache, and [refresh] skips that cache.
     */
    private fun loadLists(refresh: Boolean, reread: Boolean = refresh) {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api ?: return
        if (!m.repoReady) return
        val wanted = (
            GithubMapping.queries(m.segment, m.chips) +
                GithubMapping.pullQueries(m.chips.copy(prState = GithubStateFilter.Open)).take(1) +
                GithubMapping.issueQueries(m.chips.copy(issueState = GithubStateFilter.Open)).take(1)
            ).map { it.filter }.distinct()
        val toLoad = if (reread) wanted else wanted.filter { m.lists[it]?.list == null || m.lists[it]?.error != null }
        if (toLoad.isEmpty()) return
        model.update { s ->
            s.copy(
                refreshing = refresh,
                lists = s.lists + toLoad.associateWith { (s.lists[it] ?: ListDoc()).copy(loading = true) },
            )
        }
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

    private fun homeUi(m: GithubModel): GithubHomeUiState {
        val now = clock()
        if (m.checkout == null) return GithubHomeUiState(body = GithubHomeBody.NoProject)
        val context = m.context
        if (context == null) {
            val error = m.contextError
            return GithubHomeUiState(body = if (error == null) GithubHomeBody.Loading else GithubHomeBody.Failed(GithubMapping.failure(error)))
        }
        val repo = (context.repo as? GithubRepo.Resolved)?.origin
        val setup = GithubMapping.setup(context.auth, context.repo is GithubRepo.NotGithub, computerName() ?: "your computer")
        if (setup != null) {
            return GithubHomeUiState(
                body = GithubHomeBody.Setup(setup.copy(checking = m.checking, copied = m.copiedCommand)),
                repo = repo?.slug,
                signedOut = context.auth is GithubAuth.SignedOut,
            )
        }
        val queries = GithubMapping.queries(m.segment, m.chips)
        val docs = queries.associate { it.role to m.lists[it.filter] }
        val loaded = docs.mapNotNull { (role, doc) -> doc?.list?.let { role to it.items } }.toMap()
        val sections = GithubMapping.sections(m.segment, loaded, now)
        val firstError = docs.values.firstNotNullOfOrNull { it?.error }
        val body = when {
            sections == null && firstError != null -> GithubHomeBody.Failed(GithubMapping.failure(firstError))
            sections == null -> GithubHomeBody.Loading
            sections.isEmpty() -> GithubHomeBody.Items(emptyList(), GithubMapping.emptyText(m.segment, m.chips))
            else -> GithubHomeBody.Items(sections)
        }
        val openPulls = m.lists[GithubMapping.pullQueries(m.chips.copy(prState = GithubStateFilter.Open)).first().filter]?.list
        val openIssues = m.lists[GithubMapping.issueQueries(m.chips.copy(issueState = GithubStateFilter.Open)).first().filter]?.list
        val primary = docs[queries.first().role]
        val stale = primary?.error?.takeIf { primary.list != null }?.let {
            val age = GithubMapping.shortAge(primary.list!!.fetchedAt, now)
            "${if (it.code == GithubCodes.RATE_LIMITED) "GitHub rate limit reached." else "Couldn't refresh."} Showing the list from ${if (age == "now" || age.isEmpty()) "just now" else "$age ago"}."
        }
        return GithubHomeUiState(
            body = body,
            repo = repo?.slug,
            segment = m.segment,
            pullCount = openPulls?.items?.size,
            issueCount = openIssues?.items?.size,
            listing = true,
            filters = filtersUi(m),
            refreshing = m.refreshing,
            footer = if (body is GithubHomeBody.Items) GithubMapping.footer(primary?.list?.fetchedAt, now) else null,
            notice = stale ?: GithubMapping.loginNotice(context.auth),
            sheet = sheetUi(m),
            searchOpen = m.searchOpen,
            search = m.chips.search,
        )
    }

    private fun stateOptions(segment: GithubSegment): List<Pair<GithubStateFilter, String>> = when (segment) {
        GithubSegment.Issues -> listOf(GithubStateFilter.Open to "Open", GithubStateFilter.Closed to "Closed", GithubStateFilter.All to "All states")
        else -> listOf(
            GithubStateFilter.Open to "Open",
            GithubStateFilter.Draft to "Draft",
            GithubStateFilter.Merged to "Merged",
            GithubStateFilter.Closed to "Closed",
            GithubStateFilter.All to "All states",
        )
    }

    private fun currentState(m: GithubModel) = if (m.segment == GithubSegment.Issues) m.chips.issueState else m.chips.prState

    private fun filtersUi(m: GithubModel): GithubFiltersUi? {
        if (m.segment == GithubSegment.Checks) return null
        val state = currentState(m)
        val stateLabel = stateOptions(m.segment).firstOrNull { it.first == state }?.second ?: "Open"
        val assignee = when (val a = m.chips.assignee) {
            GithubAssignee.Anyone -> GithubChipUi("Mine", false)
            GithubAssignee.Me -> GithubChipUi("Assigned to me", true)
            GithubAssignee.Unassigned -> GithubChipUi("Unassigned", true)
            is GithubAssignee.User -> GithubChipUi(a.login, true)
        }
        val labels = m.chips.labels
        val label = when (labels.size) {
            0 -> GithubChipUi("Label", false)
            1 -> GithubChipUi(labels.first(), true)
            else -> GithubChipUi("${labels.size} labels", true)
        }
        return GithubFiltersUi(GithubChipUi(stateLabel, state != GithubStateFilter.All), assignee, label)
    }

    private fun sheetUi(m: GithubModel): GithubFilterSheet? = when (m.sheet) {
        null -> null
        GithubFilterKind.State -> GithubFilterSheet.PickOne(
            GithubFilterKind.State,
            "State",
            stateOptions(m.segment).map { (state, label) -> GithubPick(state.wire, label, state == currentState(m)) },
        )
        GithubFilterKind.Assignee -> GithubFilterSheet.PickOne(
            GithubFilterKind.Assignee,
            "Assignee",
            listOf(
                GithubPick("anyone", "Anyone", m.chips.assignee == GithubAssignee.Anyone),
                GithubPick("me", "Assigned to me", m.chips.assignee == GithubAssignee.Me),
                GithubPick("unassigned", "Unassigned", m.chips.assignee == GithubAssignee.Unassigned),
            ),
        )
        GithubFilterKind.Label -> GithubFilterSheet.Labels(
            options = m.meta?.labels.orEmpty().map { GithubPick(it.name, it.name, it.name in m.chips.labels) },
            loading = m.meta == null && m.metaError == null,
            error = m.metaError,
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
        return combine(model, writable) { m, write -> itemUi(m, key, write) }.distinctUntilChanged()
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
            is GithubItemEvent.Composer -> updateItem(key) { it.copy(composer = if (event.open) it.composer ?: GithubComposerUi() else null) }
            is GithubItemEvent.Draft -> updateItem(key) { it.copy(composer = (it.composer ?: GithubComposerUi()).copy(draft = event.text, error = null)) }
            GithubItemEvent.SendComment -> sendComment(key)
            GithubItemEvent.ToggleState -> {
                val open = doc.detail?.item?.state == GithubItemState.Open || doc.detail?.item?.state == GithubItemState.Draft
                setState(key, if (open) GithubStateAction.Close(GithubCloseReason.Completed) else GithubStateAction.Reopen)
            }
            GithubItemEvent.CloseNotPlanned -> setState(key, GithubStateAction.Close(GithubCloseReason.NotPlanned))
            GithubItemEvent.Undo -> doc.undo?.let { setState(key, it, undoable = false) }
            GithubItemEvent.DismissToast -> updateItem(key) { it.copy(toast = null, undo = null) }
            is GithubItemEvent.HandOffSheet -> updateItem(key) { it.copy(handOffs = event.open) }
            is GithubItemEvent.HandOff -> {
                updateItem(key) { it.copy(handOffs = false) }
                handOff(key, event.handOff)
            }
            GithubItemEvent.OpenOnGithub -> doc.detail?.item?.url?.takeIf { it.isNotBlank() }?.let { _nav.tryEmit(GithubNav.OpenUrl(it)) }
            GithubItemEvent.CopyLink -> doc.detail?.item?.url?.takeIf { it.isNotBlank() }?.let {
                _nav.tryEmit(GithubNav.Copy(it))
                updateItem(key) { d -> d.copy(toast = GithubToastUi("Link copied")) }
            }
        }
    }

    private fun merge(key: ItemKey, action: GithubMergeAction, done: String) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        updateItem(key) { it.copy(merging = true) }
        viewModelScope.launch {
            val result = api.merge(checkout.root, key.number, action)
            updateItem(key) {
                when (result) {
                    is WorkspaceResult.Ok -> it.copy(merging = false, mergeSheet = false, toast = GithubToastUi(done))
                    is WorkspaceResult.Failed -> it.copy(merging = false, toast = GithubToastUi(writeFailure(result, "GitHub refused the merge")))
                }
            }
            if (result is WorkspaceResult.Ok) {
                loadItem(key, refresh = true)
                loadLists(refresh = true)
            }
        }
    }

    private fun sendComment(key: ItemKey) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        val draft = model.value.items[key]?.composer?.draft?.trim().orEmpty()
        if (draft.isEmpty()) return
        updateItem(key) { it.copy(composer = it.composer?.copy(sending = true, error = null)) }
        viewModelScope.launch {
            val result = api.comment(checkout.root, key.kind, key.number, draft)
            updateItem(key) { doc ->
                when (result) {
                    is WorkspaceResult.Ok -> doc.copy(
                        composer = null,
                        detail = doc.detail?.let { d -> d.copy(comments = d.comments + result.value, item = d.item.copy(commentCount = d.item.commentCount + 1)) },
                    )
                    is WorkspaceResult.Failed -> doc.copy(
                        composer = doc.composer?.copy(sending = false, error = writeFailure(result, "GitHub didn't accept the comment")),
                    )
                }
            }
        }
    }

    private fun setState(key: ItemKey, action: GithubStateAction, undoable: Boolean = true) {
        val checkout = model.value.checkout ?: return
        val api = api ?: return
        updateItem(key) { it.copy(stateBusy = true, toast = null, undo = null) }
        viewModelScope.launch {
            val result = api.setState(checkout.root, key.kind, key.number, action)
            val noun = if (key.kind == GithubItemKind.Pr) "Pull request" else "Issue"
            updateItem(key) {
                when (result) {
                    is WorkspaceResult.Ok -> when (action) {
                        is GithubStateAction.Close -> it.copy(
                            stateBusy = false,
                            toast = GithubToastUi("$noun closed", undo = undoable),
                            undo = if (undoable) GithubStateAction.Reopen else null,
                            detail = it.detail?.let { d -> d.copy(item = d.item.copy(state = GithubItemState.Closed), stateReason = action.reason) },
                        )
                        GithubStateAction.Reopen -> it.copy(
                            stateBusy = false,
                            toast = GithubToastUi("$noun reopened"),
                            detail = it.detail?.let { d -> d.copy(item = d.item.copy(state = GithubItemState.Open), stateReason = null) },
                        )
                    }
                    is WorkspaceResult.Failed -> it.copy(stateBusy = false, toast = GithubToastUi(writeFailure(result, "Couldn't change the state")))
                }
            }
            if (result is WorkspaceResult.Ok) {
                loadItem(key, refresh = true)
                loadLists(refresh = true)
            }
        }
    }

    private fun writeFailure(failed: WorkspaceResult.Failed, lead: String): String {
        if (failed.isReadOnly()) {
            model.update { it.copy(refusedWrites = true) }
            return GithubMapping.READ_ONLY
        }
        return "$lead: ${GithubMapping.failure(failed)}"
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

    private fun itemUi(m: GithubModel, key: ItemKey, write: Boolean): GithubItemUiState {
        val now = clock()
        val doc = m.items[key] ?: ItemDoc()
        val detail = doc.detail
        val canWrite = write && !m.refusedWrites
        val title = "${if (key.kind == GithubItemKind.Pr) "Pull request" else "Issue"} #${key.number}"
        val body = when {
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
            readOnlyReason = if (canWrite) null else GithubMapping.READ_ONLY,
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
            headRef = pr?.headRef.orEmpty(),
            baseRef = pr?.baseRef.orEmpty(),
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
        return model.map { checksUi(it, number) }.distinctUntilChanged()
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

    private fun checksUi(m: GithubModel, number: Long): GithubChecksUiState {
        val doc = m.checks[number] ?: ChecksDoc()
        val checks = doc.checks
        val failed = checks?.checks.orEmpty().filter { it.status == GithubCheckStatus.Failure }
        val one = failed.singleOrNull()
        val body = when {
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
            canAskToFix = failed.isNotEmpty(),
        )
    }

    private fun updateChecks(number: Long, change: (ChecksDoc) -> ChecksDoc) {
        model.update { m -> m.copy(checks = m.checks + (number to change(m.checks[number] ?: ChecksDoc()))) }
    }

    private companion object {
        /** Most failed job logs read for one PR, as the web client's Fix CI (`fix-ci.ts` FIX_CI_MAX_LOGS). */
        const val MAX_LOGS = 5
    }
}
