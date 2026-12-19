package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable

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

/** Where the agent edits files (the phone worktree strip, `context-strip.tsx`). */
enum class WorkspaceMode(val label: String) {
    Current("Current checkout"),
    Existing("Existing worktree"),
    New("New worktree"),
}

@Immutable
data class LauncherWorkspace(
    val mode: WorkspaceMode = WorkspaceMode.Current,
    /** The current branch; null is a detached HEAD. */
    val branch: String? = "main",
    /** A new worktree's base branch. */
    val baseBranch: String? = branch,
    /** The picked existing worktree. */
    val worktree: String? = null,
    /** Why a mode cannot be picked (`No worktrees yet`, a read-only server), by mode. */
    val disabledReasons: Map<WorkspaceMode, String> = emptyMap(),
)

/** Sheets the launcher opens. */
enum class LauncherSheet { Add, Projects, Workspace }

/**
 * The full-screen new chat launcher (`AgentLauncher.tsx`, phone): the hero, the composer card with
 * status banners, the toolbar with `Start agent chat`, and the worktree strip. The agent is only
 * picked here; nothing starts until Send.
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
    val launching: Boolean = false,
    val banner: LauncherBanner? = null,
    /** Null hides the strip (quick chat, or not a git repository). */
    val workspace: LauncherWorkspace? = null,
    val projects: List<LauncherProject> = emptyList(),
    val projectId: String? = null,
    val sheet: LauncherSheet? = null,
) {
    val heroText: String get() = if (projectName != null) "What should we do in $projectName?" else "What should we do?"
    val placeholder: String get() = if (enabled) ComposerUiState.PLACEHOLDER else "Composer unavailable"
    val canLaunch: Boolean get() = canLaunch(this)
}

/**
 * `canLaunch` (`AgentLauncher.tsx:1714-1723`): a ready agent, some text, a base branch for a new
 * worktree, a picked worktree for an existing one, and no launch in flight.
 */
fun canLaunch(state: LauncherUiState): Boolean {
    if (!state.enabled || !state.agentReady || state.launching || state.draft.isBlank) return false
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
    data object CloseSheet : LauncherEvent
    data class InsertTrigger(val trigger: String) : LauncherEvent
    data class PickProject(val projectId: String) : LauncherEvent
    data class PickWorkspace(val mode: WorkspaceMode) : LauncherEvent
    data class BannerActionTapped(val label: String) : LauncherEvent
    data class Picker(val event: ModelPickerEvent) : LauncherEvent
}

/** Applies the local part of [event]; host intents return the state unchanged. */
fun LauncherUiState.reduce(event: LauncherEvent): LauncherUiState = when (event) {
    is LauncherEvent.DraftChanged -> copy(draft = event.draft)
    LauncherEvent.OpenAddSheet -> copy(sheet = LauncherSheet.Add)
    LauncherEvent.OpenProjects -> copy(sheet = LauncherSheet.Projects)
    LauncherEvent.OpenWorkspace -> copy(sheet = LauncherSheet.Workspace)
    LauncherEvent.CloseSheet -> copy(sheet = null)
    is LauncherEvent.InsertTrigger -> copy(sheet = null, draft = draft.insert(event.trigger))
    is LauncherEvent.PickProject -> copy(sheet = null)
    is LauncherEvent.PickWorkspace -> if (workspace == null || event.mode in workspace.disabledReasons) {
        this
    } else {
        copy(sheet = null, workspace = workspace.copy(mode = event.mode))
    }
    is LauncherEvent.Picker -> copy(picker = picker.reduce(event.event))
    else -> this
}
