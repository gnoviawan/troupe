package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.workspace.WorkspaceApi
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isReadOnly
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.drafts.DraftKey
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.projects.files.BranchSheetUi
import dev.usetroupe.android.feature.projects.files.ChangeRowUi
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.files.GitBusy
import dev.usetroupe.android.feature.projects.files.GitTrouble
import dev.usetroupe.android.feature.projects.files.Tick
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

internal data class ChangesDoc(
    val loaded: Boolean = false,
    /** The last read got no answer: what shows is from an earlier one. */
    val stale: Boolean = false,
    val error: String? = null,
    /** The ticks by path from the person's first tap on; before it they follow what is staged ([CommitTicks]). */
    val chosen: Map<String, ChosenTick> = emptyMap(),
    val message: String = "",
    val messageId: Int = 0,
    /** The repository is known to have a remote; asked only for a branch that is not on it. */
    val hasRemote: Boolean = false,
    val busy: GitBusy? = null,
    val trouble: GitTrouble? = null,
    val branchSheet: BranchSheetUi? = null,
)

/**
 * Git in the Files tab: what changed, the ticks, the commit box, push and branches. An answer is
 * written only while its project is still the one that shows.
 */
internal class FilesGit(
    private val model: MutableStateFlow<FilesModel>,
    private val scope: CoroutineScope,
    private val api: () -> WorkspaceApi?,
    private val computer: () -> String,
    private val events: Events,
    private val keeper: DraftKeeper?,
) {
    interface Events {
        /** The project is on another branch than the last read said. */
        fun branchChanged()

        fun committed()

        /** A branch switch rewrote the project's files. */
        fun switched()
    }

    private var reading: Job? = null

    /** What was typed for each project, so a look at another one loses nothing. */
    private val drafts = mutableMapOf<Checkout, String>()
    private var lastId = 0

    private fun keyOf(checkout: Checkout) = DraftKey.Commit(checkout.hostId, checkout.root)

    /** The commit box of a project that comes on screen. */
    fun start(checkout: Checkout?): ChangesDoc = ChangesDoc(message = checkout?.let(drafts::get).orEmpty(), messageId = ++lastId)

    /** What an earlier run of the app kept of the commit message of [checkout], which is on screen. */
    fun recall(checkout: Checkout) {
        if (keeper == null || checkout in drafts) return
        scope.launch {
            val kept = keeper.load(keyOf(checkout))?.displayText() ?: return@launch
            // Typed while the disk was read: that counts.
            if (checkout in drafts) return@launch
            drafts[checkout] = kept
            model.update { if (it.checkout == checkout) it.copy(changes = it.changes.copy(message = kept, messageId = ++lastId)) else it }
        }
    }

    /** Reads Git again. Not while a commit or a switch runs: they read it themselves when they are done. */
    fun refresh() {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api() ?: return
        if (m.changes.busy != null) return
        reading?.cancel()
        reading = scope.launch { show(checkout, read(checkout, api)) }
    }

    private class Read(val git: GitSnapshot, val failure: WorkspaceResult.Failed?, val hasRemote: Boolean)

    private suspend fun read(checkout: Checkout, api: WorkspaceApi): Read = coroutineScope {
        val status = async { api.status(checkout.root) }
        val stat = async { api.diffStat(checkout.root) }
        val context = async { api.commitContext(checkout.root) }
        val s = status.await()
        val git = GitSnapshot(
            entries = (s as? WorkspaceResult.Ok)?.value.orEmpty(),
            stat = (stat.await() as? WorkspaceResult.Ok)?.value,
            context = (context.await() as? WorkspaceResult.Ok)?.value,
        )
        val unpublished = git.context?.let { it.branch != null && !it.hasUpstream } == true
        val branches = if (unpublished) (api.branches(checkout.root) as? WorkspaceResult.Ok)?.value.orEmpty() else emptyList()
        Read(git, s as? WorkspaceResult.Failed, hasRemote = FilesMapping.splitBranches(branches).second > 0)
    }

    private fun show(checkout: Checkout, read: Read, edit: (FilesModel) -> FilesModel = { it }) {
        val before = model.value
        val lost = read.failure?.code == WorkspaceCodes.UNREACHABLE
        // What was read last stays while the computer does not answer.
        val keep = lost && before.changes.loaded
        if (!keep && before.checkout == checkout && before.changes.loaded && read.git.context?.branch != before.git.context?.branch) events.branchChanged()
        model.update { m ->
            if (m.checkout != checkout) return@update m
            if (keep) return@update edit(m.copy(changes = m.changes.copy(stale = true)))
            val changes = m.changes.copy(
                loaded = read.failure == null,
                stale = false,
                error = read.failure?.let { FilesMapping.unread(it, computer()) },
                hasRemote = read.hasRemote,
                trouble = m.changes.trouble.takeIf { read.git.context == m.git.context },
                chosen = if (read.failure == null && read.git.entries.isEmpty()) emptyMap() else m.changes.chosen,
            )
            edit(m.copy(git = read.git, changes = changes, segment = if (m.segment == null || m.pickAgain && !m.picked) firstPage(read) ?: m.segment else m.segment, pickAgain = false))
        }
    }

    /** The tab opens on Changes when there are any, or something to push. */
    private fun firstPage(read: Read): FilesSegment? = when {
        read.failure?.code == WorkspaceCodes.UNREACHABLE -> null
        read.git.entries.isNotEmpty() || (read.git.context?.ahead ?: 0) > 0 -> FilesSegment.Changes
        else -> FilesSegment.Files
    }

    fun write(message: String) {
        model.value.checkout?.let {
            drafts[it] = message
            keeper?.changed(keyOf(it), ComposerDraft(message))
        }
        update { it.copy(message = message) }
    }

    fun tick(row: ChangeRowUi) = choose { change, choices, now ->
        if (change.path == row.path) choices[(choices.indexOf(now) + 1) % choices.size] else null
    }

    /** All or None, for every file that can be both. */
    fun tickAll(tick: Tick) = choose { _, choices, _ -> tick.takeIf { Tick.In in choices && Tick.Out in choices } }

    private fun choose(pick: (FileChange, List<Tick>, Tick) -> Tick?) = model.update { m ->
        val checkout = m.checkout ?: return@update m
        if (m.changes.busy != null) return@update m
        val prefix = FilesMapping.prefix(checkout, m.git)
        val ticks = FilesMapping.ticks(checkout, m.git, m.changes.chosen)
        val picked = m.git.changes.mapNotNull { change ->
            pick(change, CommitTicks.choices(change, change.path.startsWith(prefix)), ticks.getValue(change.path))
                ?.let { change.path to ChosenTick(change, it) }
        }
        if (picked.isEmpty()) m else m.copy(changes = m.changes.copy(chosen = m.changes.chosen + asShown(m.git, ticks) + picked))
    }

    /** Every tick as the person sees it now, so none of them changes on its own from here on. */
    private fun asShown(git: GitSnapshot, ticks: Map<String, Tick>) = git.changes.associate { it.path to ChosenTick(it, ticks.getValue(it.path)) }

    fun commit() {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api() ?: return
        val written = m.changes.message
        val (title, description) = FilesMapping.splitMessage(written)
        val ticks = FilesMapping.ticks(checkout, m.git, m.changes.chosen)
        if (m.changes.busy != null || title.isEmpty() || ticks.values.all { it == Tick.Out }) return
        reading?.cancel()
        // Stopped halfway, what is staged says something else than the person did.
        update { it.copy(busy = GitBusy.Committing, trouble = null, chosen = asShown(m.git, ticks)) }
        scope.launch {
            val prefix = FilesMapping.prefix(checkout, m.git)
            val result = if (m.git.stat?.root.isNullOrEmpty()) {
                CommitResult.NoRoot
            } else {
                TickedCommit(api, checkout.root, prefix, m.git.context?.branch).run(m.git.changes, ticks, title, description)
            }
            val trouble = FilesMapping.commitTrouble(result, computer())
            val read = read(checkout, api)
            if (trouble == null && drafts[checkout] == written) {
                drafts -= checkout
                keeper?.changed(keyOf(checkout), ComposerDraft())
            }
            show(checkout, read) { now ->
                if (trouble != null) {
                    val refused = (result as? CommitResult.Failed)?.failure
                    // A file the computer keeps out of commits says nothing about the rest of the phone's writes.
                    val readOnly = refused?.code == WorkspaceCodes.READ_ONLY || (result as? CommitResult.Failed)?.let { it.path == null && it.failure.isReadOnly() } == true
                    return@show now.copy(changes = now.changes.copy(busy = null, trouble = trouble), refusedWrites = now.refusedWrites || readOnly)
                }
                val done = now.changes.copy(busy = null, chosen = emptyMap())
                now.copy(
                    changes = if (now.changes.message == written) done.copy(message = "", messageId = ++lastId) else done,
                    toast = toast(now.git.context?.branch?.let { "Committed to $it" } ?: "Committed"),
                )
            }
            if (trouble == null) events.committed()
        }
    }

    fun push() {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api() ?: return
        val branch = m.git.context?.branch ?: return
        if (m.changes.busy != null) return
        reading?.cancel()
        update { it.copy(busy = GitBusy.Pushing, trouble = null) }
        scope.launch {
            // The host pushes the branch the folder is on, and publishes it when the remote does not have it.
            val context = api.commitContext(checkout.root)
            val onIt = (context as? WorkspaceResult.Ok)?.value
            val result = when {
                context is WorkspaceResult.Failed -> context
                onIt?.branch == branch -> api.push(checkout.root)
                else -> null
            }
            show(checkout, read(checkout, api)) { now ->
                when (result) {
                    null -> now.copy(changes = now.changes.copy(busy = null, trouble = FilesMapping.otherBranch(onIt?.branch, computer(), "pushed")))
                    is WorkspaceResult.Ok -> now.copy(
                        changes = now.changes.copy(busy = null),
                        toast = toast(if (onIt?.hasUpstream == true) "Pushed to origin" else "Published $branch"),
                    )
                    is WorkspaceResult.Failed -> now.copy(
                        changes = now.changes.copy(busy = null, trouble = FilesMapping.pushTrouble(result, branch, computer())),
                        refusedWrites = now.refusedWrites || result.isReadOnly(),
                    )
                }
            }
        }
    }

    // ---- branches ----------------------------------------------------------------------------

    fun openBranches() {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api() ?: return
        update { it.copy(branchSheet = BranchSheetUi(current = m.git.context?.branch, upstream = FilesMapping.upstream(m.git.context))) }
        scope.launch {
            val result = api.branches(checkout.root)
            if (model.value.checkout != checkout) return@launch
            val (local, remote) = FilesMapping.splitBranches((result as? WorkspaceResult.Ok)?.value.orEmpty())
            updateSheet { it.copy(local = local, remoteCount = remote, loading = false) }
            if (result is WorkspaceResult.Failed) {
                closeBranches()
                fail("Couldn't list the branches: ${result.message}")
            }
        }
    }

    fun closeBranches() = update { it.copy(branchSheet = null) }

    fun updateSheet(change: (BranchSheetUi) -> BranchSheetUi) = update { c -> c.copy(branchSheet = c.branchSheet?.let(change)) }

    fun switchTo(name: String) {
        if (name == model.value.git.context?.branch) return closeBranches()
        onBranch("Switched to $name", "Couldn't switch to $name") { root -> switchBranch(root, name) }
    }

    fun createBranch() {
        val name = model.value.changes.branchSheet?.newName?.trim().orEmpty()
        if (name.isEmpty()) return
        onBranch("Created and switched to $name", "Couldn't create $name") { root -> createBranch(root, name) }
    }

    private fun onBranch(done: String, failed: String, move: suspend WorkspaceApi.(String) -> WorkspaceResult<Unit>) {
        val m = model.value
        val checkout = m.checkout ?: return
        val api = api() ?: return
        if (m.changes.busy != null) return
        reading?.cancel()
        update { it.copy(branchSheet = null, busy = GitBusy.Switching, trouble = null) }
        scope.launch {
            val result = api.move(checkout.root)
            show(checkout, read(checkout, api)) { now ->
                val free = now.copy(changes = now.changes.copy(busy = null))
                if (result is WorkspaceResult.Ok) free.copy(toast = toast(done)) else free
            }
            if (model.value.checkout != checkout) return@launch
            when (result) {
                is WorkspaceResult.Ok -> events.switched()
                // `git_api.rs:953-969`: an agent turn is running in this checkout.
                is WorkspaceResult.Failed -> fail(
                    if (result.code == "DESTRUCTIVE_OP_BLOCKED") "$failed. An agent is working in this project. Try again when it is done." else "$failed: ${result.message}",
                )
            }
        }
    }

    /** Said on whichever page shows. */
    private fun fail(text: String) = model.update { it.copy(notice = text, changes = it.changes.copy(trouble = GitTrouble(text))) }

    fun toast(text: String): ToastMessage = ToastMessage((++lastId).toLong(), text)

    private fun update(change: (ChangesDoc) -> ChangesDoc) = model.update { it.copy(changes = change(it.changes)) }
}
