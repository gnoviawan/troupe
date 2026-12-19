package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import dev.usetroupe.android.core.model.BackgroundCommand

/**
 * Everything the chat's work chrome draws: the plan bar at the top of the chat column, the status
 * rail floating under it, and the rail's phone sheets. Plain immutable data; the wiring unit maps
 * the session store onto it (`useAcpStore` plans, `useCurrentTurnSubagents`,
 * `sessionBackgroundCommands`, `useChatChangedFiles`, `useGitStatusStore`, `useChangesSeen`).
 *
 * Ephemeral view state stays inside the composables: which sheet is open, the plan's collapse,
 * which disclosures are open, the discard confirm.
 */
@Immutable
data class ChatWorkUiState(
    val plan: PlanUiState = PlanUiState(),
    val rail: StatusRailUiState = StatusRailUiState(),
    /** Clock for live elapsed times; the wiring unit ticks it every second while something runs. */
    val nowMs: Long = 0,
    /** The chat's agent process is live: only then can a subagent still run. */
    val agentLive: Boolean = true,
    /** The chat has a working directory: file rows offer "Open file". */
    val canOpenFiles: Boolean = true,
    /** A Background row asked the transcript to show one tool call card. */
    val reveal: ToolReveal? = null,
)

/** `useToolCallRevealStore.reveal(sessionId, toolCallId)`: a new [nonce] reveals again. */
@Immutable
data class ToolReveal(val toolCallId: String, val nonce: Long)

/** The plan bar (`PlanPanel.tsx`); no entries renders nothing. */
@Immutable
data class PlanUiState(
    val entries: List<PlanItem> = emptyList(),
    /** The phone starts the bar collapsed (`defaultCollapsed={isMobileShell}`). */
    val defaultCollapsed: Boolean = true,
    /** Keyboard up with an approval pending (`compactDock`): forced collapsed, a tap still toggles. */
    val forceCollapsed: Boolean = false,
)

/** The three rail segments, top to bottom (`KIND_ORDER`, `ChatStatusChips.tsx:37`). */
enum class StatusKind(val title: String) { Subagents("Subagents"), Background("Background"), Changes("Changed files") }

@Immutable
data class StatusRailUiState(
    /** The phone keyboard is open or the reconnect overlay shows: the rail fades out. */
    val hidden: Boolean = false,
    /** The current turn's subagents, in launch order (`useCurrentTurnSubagents`). */
    val subagents: List<SubagentRowState> = emptyList(),
    /** Background subagents the agent waits on (`useBackgroundWait`). */
    val waitingBackground: Int = 0,
    val backgroundCommands: List<BackgroundCommand> = emptyList(),
    val changes: ChangesUiState = ChangesUiState(),
)

/** One subagent row: what `SubagentRow` reads, resolved (`SubagentRow.tsx:244-328`). */
@Immutable
data class SubagentRowState(
    val toolCallId: String,
    val title: String,
    val status: SubagentStatus,
    /** Running and `requires_action`: "Needs input" in the warning tone. */
    val waiting: Boolean = false,
    val detail: String? = null,
    val detailFailed: Boolean = false,
    val elapsedMs: Long? = null,
    /** The phone sheet shows a Stop square (`canStop`, `use-stop-subagent.ts:27-28`). */
    val canStop: Boolean = false,
    val stopping: Boolean = false,
)

/** Git's file states (`GIT_STATUS_LABELS`, `components/git/git-status-badge.tsx:5-12`). */
enum class ChangedFileStatus(val label: String) {
    Added("Added"),
    Modified("Modified"),
    Deleted("Deleted"),
    Renamed("Renamed"),
    Untracked("Untracked"),
    Staged("Staged"),
}

/** One changed file. [dir] is the folder relative to the repo or cwd, as the row shows it. */
@Immutable
data class ChangedFile(
    val path: String,
    val dir: String,
    val added: Int = 0,
    val removed: Int = 0,
    val status: ChangedFileStatus? = null,
)

/** What the Changed files panel shows (`ChangesPanel.tsx:197-202,280-284`). */
enum class ChangesPhase {
    /** The first Git read takes over 400ms with no files yet: four skeleton rows. */
    Loading,
    Ready,
}

@Immutable
data class ChangesUiState(
    val files: List<ChangedFile> = emptyList(),
    val phase: ChangesPhase = ChangesPhase.Ready,
    /** Git status or a discard failed: the alert replaces the rows. */
    val error: String? = null,
    /** Git is available (`onOpenGit`): "Open in Git" and the 4-row cap. Quick chats have none. */
    val gitAvailable: Boolean = true,
    /** Git source, remote writes allowed, repo not write-blocked: "Discard all" shows. */
    val canDiscard: Boolean = false,
    /** The agent turn runs: "Discard all" is disabled. */
    val turnActive: Boolean = false,
    val discarding: Boolean = false,
    /** Git status failed after it had read once: the rail's failed mark. */
    val gitFailed: Boolean = false,
    /** Unseen changes: the rail's new mark, cleared when the sheet opens. */
    val hasNew: Boolean = false,
    /** Quick chats hide the Changes segment. */
    val hidden: Boolean = false,
)

/** What the work rows and chrome ask of the app. They never touch the network or the editor. */
sealed interface WorkEvent {
    /** Open [path] in the editor, at [line] when known (tool card, diff header). */
    data class OpenFile(val path: String, val line: Int? = null) : WorkEvent

    /** A Changed files row: the sheet closed, open the file (`openChangedFile`). */
    data class OpenChangedFile(val path: String) : WorkEvent

    /** "Open in Git" or "Show N more": the sheet closed, open the Git sheet. */
    data object OpenGit : WorkEvent

    /** Confirmed "Discard N files". */
    data class DiscardAll(val paths: List<String>) : WorkEvent

    /** "Try again" on the Git status alert. */
    data object RetryGitStatus : WorkEvent

    /** The Changes sheet opened: mark the files seen (`useChangesSeen.markSeen`). */
    data object ChangesSeen : WorkEvent

    /** A Background row: the sheet closed, reveal its tool call card. */
    data class RevealToolCall(val toolCallId: String) : WorkEvent

    /** A subagent row: open its panel (the full-screen subagent sheet). */
    data class OpenSubagent(val toolCallId: String, val siblings: List<String>) : WorkEvent

    /** Confirmed "Stop agent?". */
    data class StopSubagent(val toolCallId: String) : WorkEvent
}

/**
 * What every work row reads besides its own item: the clock, the agent's liveness, background
 * commands by tool call, and the pending reveal. [ChatWorkScreen] provides it from its state; a
 * transcript that draws work rows elsewhere provides its own.
 */
@Immutable
data class WorkEnvironment(
    val nowMs: Long = 0,
    val agentLive: Boolean = true,
    val canOpenFiles: Boolean = true,
    val backgroundByToolCall: Map<String, BackgroundCommand> = emptyMap(),
    val reveal: ToolReveal? = null,
    val onEvent: (WorkEvent) -> Unit = {},
)

/**
 * Dynamic, not static: [WorkEnvironment.nowMs] ticks every second while a turn runs, and a static
 * local would recompose the whole chat column under [ChatWorkScreen] (transcript, every visible row,
 * composer) on each tick. A dynamic one recomposes only the rows that read it.
 */
val LocalWorkEnvironment = compositionLocalOf { WorkEnvironment() }

/** The environment a [ChatWorkUiState] implies. */
fun ChatWorkUiState.environment(onEvent: (WorkEvent) -> Unit): WorkEnvironment = WorkEnvironment(
    nowMs = nowMs,
    agentLive = agentLive,
    canOpenFiles = canOpenFiles,
    backgroundByToolCall = rail.backgroundCommands.associateBy { it.toolCallId },
    reveal = reveal,
    onEvent = onEvent,
)

/** A transcript subagent's row state from its dispatch call (`SubagentRow.tsx:244-328`). */
fun subagentRowState(call: WorkToolCall, status: SubagentStatus, nowMs: Long): SubagentRowState {
    val record = call.subagent
    return SubagentRowState(
        toolCallId = call.toolCallId,
        title = record?.title ?: call.title ?: "Subagent",
        status = status,
        waiting = isSubagentWaiting(call, status),
        detail = listOfNotNull(record?.agentName, record?.detail).joinToString(" · ").ifEmpty { null },
        detailFailed = record?.detailFailed == true || status == SubagentStatus.Failed,
        elapsedMs = subagentDurationMs(call, status, nowMs),
        canStop = status == SubagentStatus.Running && record?.canStop == true,
    )
}
