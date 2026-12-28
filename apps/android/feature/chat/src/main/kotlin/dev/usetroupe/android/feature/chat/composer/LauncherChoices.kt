package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.workspace.WorktreeApi

/** Where the agent works on the files. */
enum class WorkspaceMode(val label: String) {
    Current("This folder"),
    Existing("Existing worktree"),
    New("New worktree"),
}

/** A worktree the chat can run in. */
@Immutable
data class LauncherWorktree(
    val path: String,
    val name: String,
    val branch: String,
    /** The title of the newest chat that runs in it. */
    val usedBy: String? = null,
    /** Why no chat can run in it; null when one can. */
    val disabledReason: String? = null,
)

/** Where a chat of the picked project will run, and where else it could. */
@Immutable
data class LauncherWorkspace(
    val mode: WorkspaceMode = WorkspaceMode.Current,
    /** What the project's folder has checked out; null on a detached HEAD. */
    val branch: String? = "main",
    /** What a new worktree starts from; null when the repository has nothing to start from. */
    val baseBranch: String? = branch,
    /** The branches a new worktree can start from, the current one first. */
    val bases: List<String> = listOfNotNull(baseBranch),
    /** The branch a new worktree gets when the user names none (`chat/1a2b3c4d`). */
    val proposedBranch: String = "",
    /** What the user typed as its name; null or blank keeps [proposedBranch]. */
    val typedBranch: String? = null,
    /** The picked existing worktree. */
    val worktree: LauncherWorktree? = null,
    /** The project's worktrees. */
    val worktrees: List<LauncherWorktree> = emptyList(),
    /** Why a mode cannot be picked, by mode. */
    val disabledReasons: Map<WorkspaceMode, String> = emptyMap(),
) {
    /** The branch the new worktree will be on: [typedBranch] made into a branch name, else [proposedBranch]. */
    val newBranch: String get() = typedBranch?.let(WorktreeApi::branchName)?.ifEmpty { null } ?: proposedBranch

    /** What the branch chip says: the branch the chat will work on, or that it gets a new one. */
    val label: String
        get() = when (mode) {
            WorkspaceMode.Current -> branch ?: "Detached"
            WorkspaceMode.New -> mode.label
            WorkspaceMode.Existing -> worktree?.branch ?: mode.label
        }

    companion object {
        const val NO_WORKTREES = "No worktrees yet"
        const val NOTHING_TO_START_FROM = "No branch to start from"
        const val OUTSIDE = "Outside the project folder. Open it on the computer."
    }
}

/** How much the agent does on its own, in the words of the app. A mode this app does not know keeps the agent's words. */
@Immutable
data class LauncherMode(
    val id: String,
    val title: String,
    val detail: String?,
    /** The chip's one word. */
    val chip: String,
    /** Picking it needs a yes first. */
    val risky: Boolean,
    /** This app cannot tell whether it asks; it is drawn in the warning colour too. */
    val unknown: Boolean = false,
) {
    companion object {
        fun of(agentId: String?, id: String, name: String, description: String? = null): LauncherMode {
            val risky = isRiskyMode(agentId, id)
            val (title, detail, chip) = when (id.takeIf { !risky || it == "bypassPermissions" }) {
                "default" -> Triple("Always ask", "Asks before edits and commands", "Ask")
                "acceptEdits" -> Triple("Accept edits", "Edits on its own, asks before commands", "Accept edits")
                "plan" -> Triple("Plan mode", "Reads and plans, changes nothing", "Plan")
                "bypassPermissions" -> Triple("Bypass permissions", "Never asks. For throwaway folders", "Bypass")
                else -> Triple(name, if (risky) description ?: "Never asks" else modeDetail(agentId, id, description), name)
            }
            return LauncherMode(id, title, detail, chip, risky, unknown = isUnknownMode(agentId, id))
        }
    }
}

/** A connector the new chat will have. */
@Immutable
data class LauncherConnector(val id: String, val name: String, val logoUrl: String? = null)

/** The modes the picked agent offers; empty when it has none or none is known yet. */
val ModelPickerState.launcherModes: List<LauncherMode>
    get() = modeOption?.choices.orEmpty().map { LauncherMode.of(modeAgent, it.value, it.name, it.description) }

/**
 * The agent the modes are judged by: the registry's, also for one the reader set up by hand from its
 * template. The config id of that one says nothing of what its modes let it do. Not [ModelPickerState.logo],
 * which can be the agent the next message goes to.
 */
internal val ModelPickerState.modeAgent: String get() = agent?.logo?.templateId?.takeIf { it.isNotBlank() } ?: agentId

/** Null too while another agent takes over next: that one starts in its own mode. */
internal val ModelPickerState.modeOption: AgentOption.Choice?
    get() = if (armedId != null) null else options.filterIsInstance<AgentOption.Choice>().firstOrNull { it.isMode }

/** What the pill says of the model before Send. */
internal const val DEFAULT_MODEL = "Default model"
