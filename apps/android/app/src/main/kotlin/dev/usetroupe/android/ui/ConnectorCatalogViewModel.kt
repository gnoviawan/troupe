package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.connectors.ConnectorInstall
import dev.usetroupe.android.core.data.connectors.ConnectorsState
import dev.usetroupe.android.core.data.connectors.HostConnectors
import dev.usetroupe.android.core.data.connectors.InstallState
import dev.usetroupe.android.core.data.connectors.InstallTarget
import dev.usetroupe.android.core.data.connectors.cannot
import dev.usetroupe.android.core.data.connectors.facts
import dev.usetroupe.android.core.data.connectors.warningWords
import dev.usetroupe.android.core.data.connectors.words
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isTooOld
import dev.usetroupe.android.core.model.CatalogItem
import dev.usetroupe.android.feature.settings.SettingsComputer
import dev.usetroupe.android.feature.settings.connectors.CatalogEvent
import dev.usetroupe.android.feature.settings.connectors.CatalogListUi
import dev.usetroupe.android.feature.settings.connectors.CatalogRow
import dev.usetroupe.android.feature.settings.connectors.CatalogUi
import dev.usetroupe.android.feature.settings.connectors.InstallUi
import dev.usetroupe.android.feature.settings.connectors.ReviewUi
import dev.usetroupe.android.session.HostWorkspace
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

/** "Add a connector": the catalog of the computer in use, and one install from it at a time. */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectorCatalogViewModel(
    private val workspace: StateFlow<HostWorkspace?>,
    private val computer: StateFlow<SettingsComputer?>,
    private val shared: ConnectorsViewModel,
) : ViewModel() {
    /** What was asked of which computer. [visit] asks the same again. */
    private data class Asked(val hostId: String?, val query: String, val visit: Int)

    private sealed interface Found {
        data object Loading : Found

        data class Failed(val words: String) : Found

        data class Ready(val popular: List<CatalogItem>, val items: List<CatalogItem>, val next: String?, val loadingMore: Boolean = false) : Found
    }

    private val query = MutableStateFlow("")
    private val visit = MutableStateFlow(0)
    private val found = MutableStateFlow<Pair<Asked?, Found>>(null to Found.Loading)

    /** The logos by computer and item; one that did not come is an empty text. */
    private val icons = MutableStateFlow<Map<Pair<String, String>, String>>(emptyMap())
    private val iconsAtOnce = Semaphore(ICONS_AT_ONCE)

    /** An install and the item it is of, on the computer it began on. */
    private class Adding(val workspace: HostWorkspace, val item: CatalogItem, val install: ConnectorInstall)

    private val adding = MutableStateFlow<Adding?>(null)

    private val sheet: Flow<InstallUi?> = adding.flatMapLatest { now ->
        if (now == null) return@flatMapLatest flowOf<InstallUi?>(null)
        var review: InstallUi.Review? = null
        now.install.state.map { state -> state.shown(now, review).also { if (it is InstallUi.Review) review = it } }
    }

    private val added: Flow<Set<String>> = workspace.flatMapLatest { ws ->
        ws?.connectors?.list?.state?.map { state -> (state as? ConnectorsState.Ready)?.connectors.orEmpty().mapNotNullTo(HashSet()) { it.origin?.name } } ?: flowOf(emptySet())
    }

    val state: StateFlow<CatalogUi> = combine(computer, query, found, combine(added, icons, ::Pair), sheet) { now, words, (asked, answer), (have, logos), install ->
        val list = answer.takeIf { asked != null && asked.hostId == now?.id } ?: Found.Loading
        CatalogUi(now, words, list.shown(now, have, logos), install)
    }.stateIn(viewModelScope, SharingStarted.Eagerly, CatalogUi())

    init {
        viewModelScope.launch {
            workspace.map { it?.hostId }.distinctUntilChanged().drop(1).collect {
                adding.value?.install?.dismiss()
                adding.value = null
            }
        }
    }

    /** The page opened: it starts over, since the computer may have read the registry again. */
    fun onOpened() {
        query.value = ""
        visit.update { it + 1 }
    }

    /** Searches for as long as the page shows. */
    suspend fun whileShown() = combine(workspace, query, visit) { ws, words, times -> ws to Asked(ws?.hostId, words.trim(), times) }
        .distinctUntilChanged()
        .collectLatest { (ws, asked) ->
            val connectors = ws?.connectors ?: return@collectLatest
            val before = found.value
            if (before.first == asked && before.second is Found.Ready) return@collectLatest
            // Another query keeps the rows until it has its own; another computer or visit does not.
            if (before.first?.let { it.hostId == asked.hostId && it.visit == asked.visit } != true) found.value = asked to Found.Loading
            if (asked.query.isNotEmpty()) delay(TYPING)
            found.value = asked to connectors.search(asked.query)
            loadIcons(ws)
        }

    private suspend fun HostConnectors.search(words: String): Found {
        val page = when (val answer = catalog.search(words)) {
            is WorkspaceResult.Failed -> return Found.Failed(if (answer.isTooOld()) TOO_OLD else "Couldn't read the catalog.")
            is WorkspaceResult.Ok -> answer.value
        }
        // The small list the app ships with has none of them.
        val popular = if (words.isEmpty() && !page.sample) (catalog.popular() as? WorkspaceResult.Ok)?.value.orEmpty() else emptyList()
        return Found.Ready(popular, page.items.distinctBy { it.name }, page.nextCursor)
    }

    private fun Found.shown(now: SettingsComputer?, have: Set<String>, logos: Map<Pair<String, String>, String>): CatalogListUi {
        val name = now?.name ?: "the computer"
        val titles = (this as? Found.Ready)?.let { titles(it.popular + it.items) }.orEmpty()
        fun row(item: CatalogItem) = CatalogRow(
            id = item.name,
            title = titles.getValue(item.name),
            description = item.description,
            logo = now?.let { logos[it.id to item.name] }?.takeIf { it.isNotEmpty() },
            added = item.name in have,
            cannot = item.cannot(name),
        )
        return when (this) {
            Found.Loading -> CatalogListUi.Loading
            is Found.Failed -> CatalogListUi.Failed(words)
            is Found.Ready -> CatalogListUi.Ready(popular.map(::row), items.map(::row), more = next != null && !loadingMore, loadingMore = loadingMore)
        }
    }

    /** What each row is called. Of two with one name, each also says whose it is. */
    private fun titles(items: List<CatalogItem>): Map<String, String> = items.distinctBy { it.name }.groupBy { it.label }.flatMap { (label, same) ->
        val owners = same.map { it.name.substringBefore('/') }
        same.mapIndexed { i, item ->
            item.name to when {
                same.size == 1 -> label
                owners.distinct().size == same.size -> "$label (${owners[i]})"
                else -> "$label (${item.name})"
            }
        }
    }.toMap()

    fun onEvent(event: CatalogEvent) {
        val install = adding.value?.install
        when (event) {
            is CatalogEvent.Search -> query.value = event.words
            CatalogEvent.More -> more()
            CatalogEvent.Retry -> visit.update { it + 1 }
            is CatalogEvent.Add -> add(event.id)
            is CatalogEvent.Type -> install?.change(event.field, event.text)
            CatalogEvent.Review -> install?.submit()
            CatalogEvent.Back -> install?.back()
            CatalogEvent.Approve -> install?.approve()
            CatalogEvent.StartOver -> install?.startOver()
            CatalogEvent.Close -> install?.dismiss()
        }
    }

    private fun more() {
        val (asked, list) = found.value
        val ready = list as? Found.Ready ?: return
        val cursor = ready.next?.takeUnless { ready.loadingMore } ?: return
        val ws = workspace.value?.takeIf { it.hostId == asked?.hostId } ?: return
        val loading = asked to ready.copy(loadingMore = true)
        found.value = loading
        viewModelScope.launch {
            val page = (ws.connectors?.catalog?.search(asked?.query.orEmpty(), cursor) as? WorkspaceResult.Ok)?.value
            // A page that did not come ends the list: the next search asks again.
            val next = ready.copy(items = (ready.items + page?.items.orEmpty()).distinctBy { it.name }, next = page?.nextCursor)
            if (found.compareAndSet(loading, asked to next)) loadIcons(ws)
        }
    }

    private fun loadIcons(ws: HostWorkspace) {
        val catalog = ws.connectors?.catalog ?: return
        val ready = found.value.second as? Found.Ready ?: return
        (ready.popular + ready.items).filter { it.hasIcon && ws.hostId to it.name !in icons.value }.distinctBy { it.name }.forEach { item ->
            val key = ws.hostId to item.name
            icons.update { it + (key to "") }
            viewModelScope.launch {
                val icon = iconsAtOnce.withPermit { catalog.icon(item.name) } ?: return@launch
                icons.update { it + (key to "data:${icon.contentType};base64,${icon.base64}") }
            }
        }
    }

    private fun add(name: String) {
        if (adding.value?.install?.state?.value.let { it != null && it != InstallState.Idle }) return
        val ws = workspace.value ?: return
        val ready = found.value.second as? Found.Ready ?: return
        val item = (ready.popular + ready.items).firstOrNull { it.name == name } ?: return
        val target = InstallTarget.of(item) ?: return
        val now = Adding(ws, item, (ws.connectors ?: return).install())
        adding.value = now
        now.install.start(target)
        viewModelScope.launch {
            val done = now.install.state.first { it is InstallState.Done || it == InstallState.Idle } as? InstallState.Done ?: return@launch
            shared.say(ws, "${done.connector.name} is added. The next chat can use it.")
            now.install.dismiss()
        }
    }

    private fun InstallState.shown(now: Adding, before: InstallUi.Review?): InstallUi? {
        val name = computer.value?.name ?: "the computer"
        return when (this) {
            InstallState.Idle, is InstallState.Done -> null
            is InstallState.Describing -> InstallUi.Asking(target.title)
            is InstallState.Form -> InstallUi.Fields(target.title, form.fields, values, missing, error)
            is InstallState.Preparing ->
                if (form.fields.isEmpty()) InstallUi.Asking(target.title) else InstallUi.Fields(target.title, form.fields, values, busy = true)
            is InstallState.Review -> InstallUi.Review(
                target.title,
                ReviewUi(
                    title = "Add ${target.title}?",
                    facts = plan.consentView.facts(name, publisherSays = now.item.description),
                    warnings = plan.consentView.warningWords(name),
                ),
                hasFields = form.fields.isNotEmpty(),
            )
            is InstallState.Installing -> before?.let { it.copy(review = it.review.copy(saving = true)) } ?: InstallUi.Asking(target.title)
            is InstallState.Failed -> InstallUi.Failed(target.title, failure.words(name), again = canStartOver)
        }
    }

    private companion object {
        const val ICONS_AT_ONCE = 4
        val TYPING = 250.milliseconds
        const val TOO_OLD = "This computer has no catalog. Update Troupe there, or add a connector with a link."
    }
}
