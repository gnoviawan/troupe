package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.ConcurrentMap
import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

/** The store key of the icon somebody picked for a project, one for every device (`shared/lww/project-icons/<id>`, `store/legacy.rs`). */
internal fun projectIconKey(project: ProjectId): String = "shared/lww/project-icons/${project.value}"

/** A project's icon as a `data:` address. [picked] in the project's settings, else the computer found it. */
@Serializable
data class ProjectIcon(val dataUri: String, val picked: Boolean = false)

/** Keeps the icons of each computer's projects on this phone, so they are there before it answers. */
interface ProjectIconStore {
    /** By project id. */
    suspend fun load(hostId: String): Map<String, ProjectIcon>

    /** Null: the project has none any more. */
    suspend fun save(hostId: String, projectId: String, icon: ProjectIcon?)
}

/**
 * The icons of one computer's projects, in the order of the desktop (`use-project-icon.ts`): the one
 * somebody picked, then the one the computer finds (`POST /project/icon`), then none, and the letter
 * shows. A project is asked for while someone collects it. The computer reads files and may ask a Git
 * host, so its answer stands for a day; the pick is watched and changes at once.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ProjectIconsRepository(
    private val link: HostLink,
    private val projects: StateFlow<ProjectsState>,
    private val scope: CoroutineScope,
    private val hostId: String,
    private val kept: ProjectIconStore?,
    private val clock: () -> Long,
    private val find: suspend (folder: String) -> WorkspaceResult<String?>,
) {
    private val known = HashMap<String, ProjectIcon>()
    private val shared = ConcurrentMap<String, StateFlow<ProjectIcon?>>()
    private val found = HashMap<String, Found>()
    private val atOnce = Semaphore(4)
    private val saving = Mutex()

    /** Where the computer has a project; no [path] is a project without a folder, and one that is not [listed] is gone. */
    private data class Folder(val listed: Boolean, val path: String?)

    /** The next one who looks after [standsMs] asks again. The answer says how long that is, also when nobody waits for it any more. */
    private inner class Found(folder: String) {
        val at = clock()
        var standsMs = DAY_MS
        val answer: Deferred<WorkspaceResult<String?>> = scope.async {
            atOnce.withPermit { find(folder) }.also {
                if (it is WorkspaceResult.Failed && it.code !in KNOWS_NO_ICONS) standsMs = if (it.code == WorkspaceCodes.UNREACHABLE) 0 else MINUTE_MS
            }
        }
    }

    /** What the computer has stored for a project. [Unread] until it said so, and for good on one that has no store. */
    private sealed interface Pick {
        data object Unread : Pick

        data class Read(val icon: ProjectIcon?) : Pick
    }

    private val loading = scope.launch {
        if (kept == null) return@launch
        known += kept.load(hostId)
    }

    init {
        scope.launch {
            loading.join()
            projects.filter { it.live }.map { list -> list.projects.mapTo(HashSet()) { it.id.value } }.distinctUntilChanged().collect { listed ->
                (known.keys - listed).forEach { keep(it, null) }
            }
        }
    }

    /** [project]'s icon, null while there is none. Every row of one project shares it. */
    fun of(project: ProjectId): StateFlow<ProjectIcon?> = shared.computeIfAbsent(project.value) {
        flow {
            loading.join()
            emitAll(follow(project))
        }.stateIn(scope, SharingStarted.WhileSubscribed(STOP_AFTER_MS), known[project.value])
    }

    private fun follow(project: ProjectId): Flow<ProjectIcon?> {
        val folder = projects.map { list ->
            if (list.live) list.projects.firstOrNull { it.id == project }.let { Folder(it != null, it?.path) } else null
        }.distinctUntilChanged()
        return combine(picks(project), folder, ::Pair).transformLatest { (pick, folder) ->
            val last = known[project.value]
            val picked = (pick as? Pick.Read)?.icon
            val unsure = folder == null || (pick is Pick.Unread && last?.picked == true)
            when {
                // Its pick is still in the computer's store, and would come back here.
                folder?.listed == false -> emit(keep(project.value, null))
                picked != null -> emit(keep(project.value, picked))
                unsure -> emit(last)
                else -> {
                    // A pick that was taken away does not stay until the computer found another icon.
                    emit(last?.takeUnless { it.picked })
                    val answer = folder?.path?.let { ask(it) } ?: WorkspaceResult.Ok(null)
                    // One that could not say leaves what it said before.
                    val icon = if (answer is WorkspaceResult.Ok) answer.value?.let { ProjectIcon(it) } else last?.takeUnless { it.picked }
                    emit(keep(project.value, icon))
                }
            }
        }
    }

    /** Again after every reconnect, which is when an answer that did not come is asked for once more. */
    private fun picks(project: ProjectId): Flow<Pick> = link.watch(WsWatchName.Store, projectIconKey(project))
        .mapNotNull<WatchUpdate, Pick> { update -> (update as? WatchUpdate.Store)?.let { Pick.Read(pickOf(it)) } }
        .catch { failure -> DataLog.warn("project icon watch ended: ${simpleNameOf(failure)}") }
        .onStart { emit(Pick.Unread) }

    /** `asCustomIcon` (`lib/project-custom-icons.ts`): anything but a picture is no pick. */
    private fun pickOf(update: WatchUpdate.Store): ProjectIcon? {
        if (!update.state.exists) return null
        val icon = (update.state.value as? JsonObject)?.get("data") as? JsonObject
        val uri = (icon?.get("dataUri") as? JsonPrimitive)?.contentOrNull ?: return null
        return ProjectIcon(uri, picked = true).takeIf { uri.startsWith("data:image/") && uri.length <= MAX_CHARS }
    }

    /** One request for [folder], however many wait for it and even when none does any more. */
    private suspend fun ask(folder: String): WorkspaceResult<String?> {
        val asked = found[folder]?.takeIf { clock() - it.at < it.standsMs } ?: Found(folder).also { found[folder] = it }
        val answer = asked.answer.await()
        return if (answer is WorkspaceResult.Ok && (answer.value?.length ?: 0) > MAX_CHARS) WorkspaceResult.Ok(null) else answer
    }

    private fun keep(project: String, icon: ProjectIcon?): ProjectIcon? {
        if (known[project] == icon) return icon
        if (icon == null) known.remove(project) else known[project] = icon
        // What is known by then, so the last one written is the last one known.
        if (kept != null) scope.launch { saving.withLock { kept.save(hostId, project, known[project]) } }
        return icon
    }

    private companion object {
        const val STOP_AFTER_MS = 5_000L
        const val MINUTE_MS = 60_000L
        const val DAY_MS = 24 * 60 * MINUTE_MS

        /** The largest file the computer sends, 256 KB (`project_icon/remote.rs`), as a `data:` address. */
        const val MAX_CHARS = 350_000

        /** An older computer, which has no such route. Any other refusal can be over in a moment. */
        val KNOWS_NO_ICONS = setOf(WorkspaceCodes.ROUTE_REFUSED, "HTTP_404", "not_implemented", "unsupported")
    }
}
