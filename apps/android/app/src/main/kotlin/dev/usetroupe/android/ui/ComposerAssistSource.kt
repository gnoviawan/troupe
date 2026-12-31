package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.ChatMention
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.fileMentions
import dev.usetroupe.android.core.data.composer.findMentionTrigger
import dev.usetroupe.android.core.data.composer.mentionDebounceMs
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.workspace.AgentSkill
import dev.usetroupe.android.core.data.workspace.GitFileStatus
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.composer.AddPage
import dev.usetroupe.android.feature.chat.composer.AssistEvent
import dev.usetroupe.android.feature.chat.composer.AssistFailure
import dev.usetroupe.android.feature.chat.composer.AssistLocal
import dev.usetroupe.android.feature.chat.composer.ComposerAssist
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.FileSearch
import dev.usetroupe.android.feature.chat.connectors.ConnectorsUiState
import dev.usetroupe.android.platform.logWarning
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.flow.update

/**
 * Where a composer's menus look: [searchRoot] is the folder the `@` menu searches (the chat's
 * cwd, else the project), [skillsRoot] the project whose skills the `/` menu lists
 * (`ChatInputBar.tsx`: mentions on `session.cwd`, skills on `projectRoot ?? session.cwd`).
 */
internal data class AssistTarget(
    val workspace: HostWorkspace?,
    val searchRoot: String?,
    val skillsRoot: String?,
    /** The chat the composer is in, which cannot name itself; null before it starts. */
    val chatId: String? = null,
    /** The agent the chat is on, or the one that is picked for it. */
    val agent: ComposerAgentEntry? = null,
)

/** What the composer's menus look for: the draft holds the `@` word, [local] the page open in the sheet. */
internal data class AssistLook(val draft: ComposerDraft, val local: AssistLocal) {
    /** The `@` query, or the sheet's; null when neither looks for a file. */
    val query: String?
        get() = when (local.page) {
            AddPage.Mention -> local.sheetQuery.trim()
            null -> draft.caret?.takeUnless { local.untouched }?.let { findMentionTrigger(draft.triggerText, it) }?.query
            else -> null
        }
}

/** What the host has for a composer's menus. */
internal data class AssistMenus(
    val skills: SkillsLoad = SkillsLoad(),
    val files: FileSearch = FileSearch.Idle,
    val changed: List<FileMention> = emptyList(),
    val chats: List<ChatMention> = emptyList(),
    val computer: String? = null,
    val connectors: ConnectorsUiState? = null,
)

/** This assist with what the host has. */
internal fun ComposerAssist.with(menus: AssistMenus): ComposerAssist = copy(
    skills = menus.skills.skills,
    skillsFailure = menus.skills.failure,
    files = menus.files,
    changed = menus.changed,
    chats = menus.chats,
    computerName = menus.computer,
    connectors = menus.connectors,
)

/** The `/skills` answer for a target: the skills, or the kind of failure the `/` menu shows. */
internal data class SkillsLoad(val skills: List<AgentSkill> = emptyList(), val failure: AssistFailure? = null)

/** The host's own words stay in the log: the menu gets only what the user can act on. */
private fun WorkspaceResult.Failed.assistFailure(read: String): AssistFailure {
    logWarning("TroupeConn", "composer $read read failed: $code $message")
    return if (code == WorkspaceCodes.ROUTE_REFUSED) AssistFailure.HostTooOld else AssistFailure.Failed
}

/**
 * The host data behind a composer's menus, shared by the chat and Home: the installed skills,
 * read once per target, the other chats, and the file search for the query of [AssistLook],
 * debounced, with a newer query cancelling the one in flight (`use-composer-mentions.ts`). An empty
 * query searches nothing; the sheet then lists what the project changed.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class ComposerAssistSource(
    scope: CoroutineScope,
    target: Flow<AssistTarget>,
    look: Flow<AssistLook>,
    computerName: Flow<String?> = flowOf(null),
    connectors: ConnectorsViewModel? = null,
) {
    /** Bumped by Retry, so the same read runs again. */
    private val skillsRetries = MutableStateFlow(0)
    private val searchRetries = MutableStateFlow(0)

    fun onEvent(event: AssistEvent) {
        when (event) {
            AssistEvent.RetrySkills -> skillsRetries.update { it + 1 }
            AssistEvent.RetrySearch -> searchRetries.update { it + 1 }
            else -> Unit
        }
    }

    /** The read [skills] holds the answer to. */
    private var skillsRead: Any? = null

    private val skills: Flow<SkillsLoad> = combine(target.map { it.workspace to it.skillsRoot }.distinctUntilChanged(), skillsRetries) { (ws, root), retries ->
        Triple(ws, root, retries)
    }.transformLatest { read ->
        val (ws, root) = read
        // Another target's skills carry its paths, and a failure line that stays hides the Retry tap.
        // A screen that comes back to the same target keeps its list while it reads again.
        if (read != skillsRead) emit(SkillsLoad())
        skillsRead = read
        emit(
            when (val result = ws?.files?.skills(root)) {
                is WorkspaceResult.Ok -> SkillsLoad(result.value)
                is WorkspaceResult.Failed -> SkillsLoad(failure = result.assistFailure("skills"))
                null -> SkillsLoad()
            },
        )
    }

    private val searched = target.map { it.workspace to it.searchRoot }.distinctUntilChanged()

    private val files: Flow<FileSearch> = combine(searched, look.map { it.query }.distinctUntilChanged(), searchRetries) { (ws, root), q, _ ->
        Triple(ws, root, q)
    }.transformLatest { (ws, root, q) ->
        if (ws == null || root == null || q.isNullOrEmpty()) {
            emit(FileSearch.Idle)
            return@transformLatest
        }
        emit(FileSearch.Loading(q))
        delay(mentionDebounceMs(q))
        emit(
            when (val result = ws.files.findFiles(root, q)) {
                is WorkspaceResult.Ok -> FileSearch.Done(q, fileMentions(root, result.value.hits))
                is WorkspaceResult.Failed -> FileSearch.Failed(q, result.assistFailure("file search"))
            },
        )
    }

    /** Read when the sheet's Files and chats opens. The list stays until the next read, so it is still there while the sheet closes. */
    private val changed: Flow<List<FileMention>> = combine(searched, look.map { it.local.page == AddPage.Mention }.distinctUntilChanged()) { place, open ->
        place.takeIf { open }
    }.distinctUntilChanged().transformLatest { place ->
        if (place == null) return@transformLatest
        if (place != changedIn) emit(emptyList())
        changedIn = place
        val (ws, root) = place
        if (ws != null && root != null) emit(changedFiles(ws, root))
    }.onStart { emit(emptyList()) }

    private var changedIn: Pair<HostWorkspace?, String?>? = null

    private val chats: Flow<List<ChatMention>> = target.map { it.workspace to it.chatId }.distinctUntilChanged().flatMapLatest { (ws, chatId) ->
        if (ws == null) flowOf(emptyList()) else combine(ws.chats, ws.projects) { chats, projects -> chatMentions(chats, projects.projects, chatId) }
    }.distinctUntilChanged()

    private val connectorsHere: Flow<ConnectorsUiState?> = connectors?.at(
        combine(target, look.map { it.local.page == AddPage.Connectors }.distinctUntilChanged()) { t, open ->
            ConnectorPlace(t.workspace, t.chatId, t.agent?.configId, t.agent?.name ?: "This agent", open)
        },
    ) ?: flowOf(null)

    val menus: StateFlow<AssistMenus> = combine(skills, files, changed, chats, computerName) { skills, files, changed, chats, computer ->
        AssistMenus(skills, files, changed, chats, computer)
    }.combine(connectorsHere) { menus, here -> menus.copy(connectors = here) }
        .stateIn(scope, SharingStarted.WhileSubscribed(5_000), AssistMenus())
}

/** What git reports in the folder [root], without the deleted ones: there is nothing left to name. */
private suspend fun changedFiles(ws: HostWorkspace, root: String): List<FileMention> = coroutineScope {
    val status = async { ws.files.status(root) }
    // The paths are relative to the repository, which can start above the folder.
    val repository = async { ws.files.diffStat(root) }
    val base = (repository.await() as? WorkspaceResult.Ok)?.value?.root?.trimEnd('/')
    val entries = (status.await() as? WorkspaceResult.Ok)?.value
    if (base == null || entries == null) return@coroutineScope emptyList()
    entries.filter { it.status != GitFileStatus.Deleted }.map { it.path }.distinct().map { FileMention(it, "$base/$it") }
}

/** The chats a message in [chatId] can name, newest first. */
internal fun chatMentions(chats: List<ChatSummary>, projects: List<Project>, chatId: String?): List<ChatMention> {
    val names = projects.associate { it.id to it.name }
    return chats
        .filterNot { chat -> chat.archived || chat.id.value == chatId || chat.chainIds.any { it.value == chatId } }
        .sortedByDescending { it.updatedAt.takeIf { at -> at > 0L } ?: it.createdAt }
        .map { chat ->
            ChatMention(
                id = chat.id.value,
                title = chat.displayTitle,
                place = if (chat.quick) QUICK_CHAT else chat.projectId?.let(names::get) ?: NO_PROJECT,
            )
        }
}

private const val QUICK_CHAT = "Quick chat"
private const val NO_PROJECT = "No project"
