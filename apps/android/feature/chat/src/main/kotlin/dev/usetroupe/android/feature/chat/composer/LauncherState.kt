package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.AgentLogoSpec

/** A status banner at the top of the launcher card (`launcher/banners.tsx`). */
@Immutable
data class LauncherBanner(
    val title: String,
    val body: String? = null,
    val actions: List<BannerAction> = emptyList(),
    /** Auth banners stack their buttons under the text; the rest sit beside it. */
    val stacked: Boolean = false,
) {
    companion object {
        /** `Install required` (`banners.tsx:205-247`). */
        fun installRequired(agentName: String, npmPackage: String? = null, installing: Boolean = false) = LauncherBanner(
            title = "Install required",
            body = if (npmPackage != null) {
                "Troupe will install the pinned $npmPackage package in its host cache."
            } else {
                "$agentName needs a local ACP binary before it can start chats."
            },
            actions = listOf(BannerAction(if (installing) "Installing…" else "Install", primary = true, busy = installing, icon = BannerIcon.Download)),
        )

        /** `Runtime required` with `Install uv` or `Install Node.js` (`banners.tsx:251-274`). */
        fun runtimeRequired(reason: String, uv: Boolean) =
            LauncherBanner("Runtime required", reason, listOf(BannerAction(if (uv) "Install uv" else "Install Node.js")))

        /** The single unavailable line (`status-banners.tsx`). */
        fun unavailable(reason: String?) =
            LauncherBanner(reason ?: "This ACP agent is not available on this platform.")

        /** `Authenticate to {agent}` with one button per sign-in method, the last one filled. */
        fun authRequired(agentName: String, detail: String?, methods: List<String>, signingIn: String? = null) = LauncherBanner(
            title = if (signingIn != null) "Authenticating to $agentName…" else "Authenticate to $agentName",
            body = detail,
            actions = if (signingIn != null) {
                listOf(BannerAction("Signing in with $signingIn…", primary = true, busy = true, enabled = false))
            } else {
                methods.mapIndexed { i, m -> BannerAction(m, primary = i == methods.lastIndex) }
            } + BannerAction("Retry"),
            stacked = true,
        )

        /** `{agent}: {label}` with Retry (`banners.tsx:175-200`). */
        fun setupFailed(agentName: String, label: String, detail: String?) =
            LauncherBanner("$agentName: $label", detail, listOf(BannerAction("Retry")))

        /** A new chat of another [place] did not start. There is nothing to try again here. */
        fun savedIn(place: String) = LauncherBanner("$place: the chat did not start", "Your message is saved there.")
    }
}

@Immutable
data class BannerAction(
    val label: String,
    val primary: Boolean = false,
    val busy: Boolean = false,
    val enabled: Boolean = !busy,
    val icon: BannerIcon? = null,
)

enum class BannerIcon { Download }

@Immutable
data class LauncherProject(val id: String, val name: String)

/** A recent chat's state, as a word plus a dot, or a muted spinner while it works. */
enum class RecentStatus(val word: String) {
    NeedsYou("Needs you"),
    Working("Working"),
    Failed("Failed"),
    Done("Done"),
}

/** One of the project's latest chats, listed above the composer; a tap reopens it. */
@Immutable
data class LauncherRecentChat(
    val id: String,
    val title: String,
    val agentName: String? = null,
    val agentLogo: AgentLogoSpec? = null,
    val status: RecentStatus = RecentStatus.Done,
    /** `now`, `5m`, `6:02 PM`, `Yesterday`; null when the chat has no time. */
    val time: String? = null,
) {
    /** TalkBack's one sentence for the row. */
    val label: String get() = listOfNotNull(title, status.word, time).joinToString(", ")
}

/** Sheets the launcher opens. */
enum class LauncherSheet { Add, Projects, Workspace }

/**
 * New chat (`c-new-chat`): the project's recent chats, the composer card with status banners and
 * the agent pill, and the context row (project, workspace, branch). The agent is only picked
 * here; nothing starts until Send. Home's composer draws the same state.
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
    /** The target's latest chats, newest first. Empty shows the hero instead. */
    val recent: List<LauncherRecentChat> = emptyList(),
    /** What the `+` sheet and the `@` and `/` menus offer; before Send there is no session, so skills only. */
    val assist: ComposerAssist = ComposerAssist(beforeSession = true, canPickProject = true),
    /** The computer the chat will run on, for the hero line and the workspace sheet; null while unknown. */
    val computerName: String? = null,
    /** The project's current branch (`/git/commit-context`); null when not a repository or unknown. */
    val branch: String? = null,
    /** The connectors that are on for the new chat, in the order the chip shows them. */
    val connectors: List<LauncherConnector> = emptyList(),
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

    val heroText: String get() = HERO_TEXT

    /** Chat v2 A1: "Runs on {computer} in {project}.", either half dropped when unknown. */
    val heroDetail: String? get() = when {
        computerName != null && projectName != null -> "Runs on $computerName in $projectName."
        computerName != null -> "Runs on $computerName."
        projectName != null -> "Runs in $projectName."
        else -> null
    }
    val recentTitle: String get() = if (projectName != null) "Recent in $projectName" else "Recent quick chats"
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

    companion object {
        const val HERO_TEXT = "What should we build?"
    }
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
    data object Launch : LauncherEvent

    /** System back or the close button. */
    data object Close : LauncherEvent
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
    data class BannerActionTapped(val label: String) : LauncherEvent

    /** A recent chat's row: open that chat in place of New chat. */
    data class OpenRecent(val chatId: String) : LauncherEvent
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
