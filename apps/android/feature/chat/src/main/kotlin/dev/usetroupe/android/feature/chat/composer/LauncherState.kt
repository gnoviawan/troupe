package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import java.util.Locale

/** A status banner at the top of the launcher card (`launcher/banners.tsx`). */
@Immutable
data class LauncherBanner(
    val title: String,
    val body: String? = null,
    val action: BannerAction? = null,
) {
    companion object {
        /** The agent has to be installed first, which the page Agents does. */
        fun installRequired(agentName: String) =
            LauncherBanner("Install required", "$agentName is not on this computer yet.", BannerAction.OpenAgents)

        fun runtimeRequired(reason: String) = LauncherBanner("Runtime required", reason)

        fun unavailable(reason: String?) = LauncherBanner(reason ?: "This agent does not run on this computer.")

        /** `{agent}: {label}` and Try again (`banners.tsx:175-200`). */
        fun setupFailed(agentName: String, label: String, detail: String?) =
            LauncherBanner("$agentName: $label", detail, BannerAction.TryAgain)

        /** Without its agents there is nothing to send to. [reading]: they are being read again. */
        fun agentsUnread(computer: String?, reading: Boolean = false): LauncherBanner {
            val where = computer ?: "your computer"
            return if (reading) LauncherBanner("Reading the agents on $where…") else LauncherBanner("Could not read the agents on $where.", action = BannerAction.TryAgain)
        }

        /** New chats of other [places] did not start. There is nothing to try again here. */
        fun savedIn(places: List<String>) = places.singleOrNull()
            ?.let { LauncherBanner("$it: the chat did not start", "Your message is saved there.") }
            ?: LauncherBanner("${places.size} chats did not start", "Your messages are saved in ${places.distinct().let { it.dropLast(1).joinToString().ifEmpty { null }?.plus(" and ").orEmpty() + it.last() }}.")

        /** The project a message was for is gone, so the message came to Home. */
        val FromGone = LauncherBanner("The project is gone", "Its unsent message is here now.")
    }
}

enum class BannerAction(val label: String) { TryAgain("Try again"), OpenAgents("Open Agents") }

@Immutable
data class LauncherProject(
    val id: String,
    val name: String,
    /** What its folder has checked out; null off a repository, and until the computer has said. */
    val branch: String? = null,
    /** Its folder can have a [branch], so there is a line for one, also when there is none. */
    val hasFolder: Boolean = false,
) {
    val letter: String get() = name.trim().take(1).uppercase(Locale.ROOT)
}

/** Sheets the composer opens. */
enum class LauncherSheet { Add, Projects, Workspace }

/**
 * What Home's composer draws: the card with status banners and the agent pill, and the context row
 * (project, workspace, branch). The agent is only picked here; nothing starts until Send.
 */
@Immutable
data class LauncherUiState(
    /** Null is a quick chat (no project). */
    val projectName: String?,
    val picker: ModelPickerState,
    val draft: ComposerDraft = ComposerDraft(),
    val enabled: Boolean = true,
    /** The picked agent is installed and ready to start. */
    val agentReady: Boolean = true,
    /** A chat sent from here is still starting. */
    val starting: Boolean = false,
    val banner: LauncherBanner? = null,
    /** Where the chat runs. Null for a quick chat, off a git repository, and until the computer has answered. */
    val workspace: LauncherWorkspace? = null,
    val projects: List<LauncherProject> = emptyList(),
    val projectId: String? = null,
    val sheet: LauncherSheet? = null,
    /** What the `+` sheet and the `@` and `/` menus offer; before Send there is no session, so skills only. */
    val assist: ComposerAssist = ComposerAssist(beforeSession = true, canPickProject = true),
    /** The computer the chat will run on; null while unknown. */
    val computerName: String? = null,
    /** The project's current branch (`/git/commit-context`); null when not a repository or unknown. */
    val branch: String? = null,
    /** The connectors that are on for the new chat, in the order the chip shows them. */
    val connectors: List<LauncherConnector> = emptyList(),
    /** One stay of the composer with a draft, by identity. It is another one when the composer turns to another draft. */
    val stay: Any? = null,
) {
    /** The project's folder is a git repository, so it has a branch chip. */
    val isGitRepo: Boolean get() = workspace != null || branch != null

    /** The branch chip; null hides it. */
    val branchLabel: String? get() = workspace?.label ?: branch

    /** The model the chat will run on; [DEFAULT_MODEL] when the computer does not know the agent's models. */
    val modelLabel: String
        get() = (picker.models as? ModelListState.Loaded)?.let { list -> list.models.firstOrNull { it.id == list.currentModelId }?.name } ?: DEFAULT_MODEL

    /** The effort next to it; null when the agent has none or none is known. */
    val effortLabel: String? get() = picker.effortLabel

    /** The mode the first turn runs in; null when the agent has none or none is known. */
    val mode: LauncherMode? get() = picker.launcherModes.firstOrNull { it.id == picker.modeId }

    val placeholder: String get() = when {
        !enabled -> "Composer unavailable"
        projectName != null -> "New task in $projectName"
        else -> "Ask anything"
    }
    val canLaunch: Boolean get() = canLaunch(this)

    /** Send spins in the emptied card until the chat it sent is up; the next message brings the arrow back. */
    val sendMode: SendMode
        get() = when {
            canLaunch -> SendMode.Send
            starting && draft.isBlank -> SendMode.Sending
            else -> SendMode.SendDisabled
        }

    /** The `@` or `/` menu open above the composer, if any. */
    val menu: InlineMenu? get() = if (enabled) assist.inlineMenu(draft, picker) else null
}

/**
 * `canLaunch` (`AgentLauncher.tsx:1714-1723`): a ready agent, some text, a base branch for a new
 * worktree, and a picked worktree for an existing one.
 */
fun canLaunch(state: LauncherUiState): Boolean {
    if (!state.enabled || !state.agentReady || state.draft.isBlank) return false
    val ws = state.workspace ?: return true
    return when (ws.mode) {
        WorkspaceMode.Current -> true
        WorkspaceMode.New -> ws.baseBranch != null
        WorkspaceMode.Existing -> ws.worktree != null
    }
}

sealed interface LauncherEvent {
    data class DraftChanged(val draft: ComposerDraft) : LauncherEvent

    /** Dictated [words] whose composer left before they were used: they are for the draft of [stay] ([LauncherUiState.stay]). */
    data class Spoken(val words: String, val stay: Any?) : LauncherEvent
    data object Launch : LauncherEvent
    data object OpenAddSheet : LauncherEvent
    data object OpenProjects : LauncherEvent
    data object OpenWorkspace : LauncherEvent

    /** The connector logos over the draft. */
    data object OpenConnectors : LauncherEvent
    data object CloseSheet : LauncherEvent
    data class Assist(val event: AssistEvent) : LauncherEvent
    /** Null picks a quick chat, with no project. */
    data class PickProject(val projectId: String?) : LauncherEvent

    /** Run in the project's own folder. */
    data object UseProjectFolder : LauncherEvent

    /** Run in one of [LauncherWorkspace.worktrees]. */
    data class UseWorktree(val path: String) : LauncherEvent

    /** Run in a new worktree from [LauncherWorkspace.baseBranch], made on Send. */
    data object UseNewWorktree : LauncherEvent

    /** Start the new worktree from [branch], one of [LauncherWorkspace.bases]. The sheet stays. */
    data class PickBase(val branch: String) : LauncherEvent

    /** The new worktree's branch, as typed; blank goes back to the proposed one. The sheet stays. */
    data class NameNewWorktree(val text: String) : LauncherEvent
    data class BannerActionTapped(val action: BannerAction) : LauncherEvent
    data class Picker(val event: ModelPickerEvent) : LauncherEvent
}

/** Applies the local part of [event]; host intents return the state unchanged. */
fun LauncherUiState.reduce(event: LauncherEvent): LauncherUiState = when (event) {
    is LauncherEvent.DraftChanged -> copy(draft = event.draft, assist = assist.copy(local = assist.afterEdit(event.draft)))
    LauncherEvent.OpenAddSheet -> copy(sheet = LauncherSheet.Add, assist = assist.copy(local = assist.local.copy(sheetQuery = "")))
    LauncherEvent.OpenConnectors -> copy(sheet = LauncherSheet.Add, assist = assist.copy(local = assist.local.copy(page = AddPage.Connectors, sheetQuery = "")))
    LauncherEvent.OpenProjects -> copy(sheet = LauncherSheet.Projects)
    LauncherEvent.OpenWorkspace -> copy(sheet = LauncherSheet.Workspace)
    LauncherEvent.CloseSheet -> copy(sheet = null)
    is LauncherEvent.Assist -> {
        val result = assist.reduce(draft, event.event)
        copy(draft = result.draft, assist = assist.copy(local = result.local), sheet = when {
            event.event == AssistEvent.PickProject -> LauncherSheet.Projects
            event.event.closesSheet -> null
            else -> sheet
        })
    }
    is LauncherEvent.PickProject -> copy(sheet = null)
    LauncherEvent.UseProjectFolder -> copy(sheet = null, workspace = workspace?.copy(mode = WorkspaceMode.Current, worktree = null))
    is LauncherEvent.UseWorktree -> workspace?.worktrees?.firstOrNull { it.path == event.path && it.disabledReason == null }
        ?.let { copy(sheet = null, workspace = workspace.copy(mode = WorkspaceMode.Existing, worktree = it)) } ?: this
    LauncherEvent.UseNewWorktree -> if (workspace == null || WorkspaceMode.New in workspace.disabledReasons) {
        this
    } else {
        copy(sheet = null, workspace = workspace.copy(mode = WorkspaceMode.New, worktree = null))
    }
    is LauncherEvent.PickBase -> if (event.branch in workspace?.bases.orEmpty()) {
        copy(workspace = workspace?.copy(baseBranch = event.branch))
    } else {
        this
    }
    is LauncherEvent.NameNewWorktree -> copy(workspace = workspace?.copy(typedBranch = event.text))
    is LauncherEvent.Picker -> copy(picker = picker.reduce(event.event))
    else -> this
}
