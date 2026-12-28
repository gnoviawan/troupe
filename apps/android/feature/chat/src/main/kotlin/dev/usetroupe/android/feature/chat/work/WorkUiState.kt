package dev.usetroupe.android.feature.chat.work

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LongState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.mutableLongStateOf
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.model.BackgroundCommand

/**
 * Everything the chat's work surface draws: the live strip above the composer and the Work sheet
 * it opens. Plain immutable data; the wiring unit maps the session store onto it (the plan,
 * `useCurrentTurnSubagents`, `sessionBackgroundCommands`, `useChatChangedFiles`, `useChangesSeen`).
 *
 * Ephemeral view state stays with the screen: the sheet's [WorkSheet], which disclosures are open.
 */
@Immutable
data class ChatWorkUiState(
    /** The chat's plan (`plan_update`, newest wins). */
    val plan: List<PlanItem> = emptyList(),
    /** What the strip says about the turn. */
    val status: StripStatus = StripStatus.Idle,
    /** The running turn in one line; null while nothing runs. */
    val working: WorkingLine? = null,
    /** The current turn's subagents, in launch order (`useCurrentTurnSubagents`). */
    val subagents: List<SubagentRowState> = emptyList(),
    /** Each subagent's agent logo by dispatch tool call id; a missing one draws the generic Bot. */
    val subagentLogos: Map<String, AgentLogoSpec> = emptyMap(),
    /** Background subagents the agent waits on (`useBackgroundWait`). */
    val waitingBackground: Int = 0,
    val background: List<BackgroundRow> = emptyList(),
    val changes: ChangesUiState = ChangesUiState(),
    /** On a subagent's screen: the parent chat's title, for the strip's Parent segment. */
    val parent: String? = null,
    /** The chat agent's name: "Ask Claude Code to fix", "Claude Code gets each result". */
    val agentName: String? = null,
    /** The keyboard is open or the reconnect pill shows: the strip steps aside. */
    val stripHidden: Boolean = false,
    /** Clock for live elapsed times; the wiring unit ticks it every second while something runs. */
    val nowMs: Long = 0,
    /** The chat's agent process is live: only then can a subagent still run. */
    val agentLive: Boolean = true,
    /** The chat has a working directory: file rows offer "Open file". */
    val canOpenFiles: Boolean = true,
    /** This screen can send to the agent: a failed step offers Retry and "Ask <agent> to fix". */
    val canReply: Boolean = true,
    /** The app can go on in the chat's project: Changes offers "Open in Git". */
    val canOpenGit: Boolean = true,
) {
    /** The strip, without the clock: equal while nothing it shows changed, so it skips ticks. */
    val strip: LiveStrip
        get() = liveStrip(status, changes, subagents, background.map { it.command }, parent)
}

/**
 * One background command with what its tool call shows: its terminal output and, once it ended,
 * its exit code (`tool_call_update` `_meta.terminal_output` / `terminal_exit`).
 */
@Immutable
data class BackgroundRow(val command: BackgroundCommand, val output: String = "", val exitCode: Int? = null)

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
    /** The logo of the agent that runs it; null draws the generic Bot. */
    val agentLogo: AgentLogoSpec? = null,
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
    /** Changed since the user last opened its diff: the blue dot. */
    val unseen: Boolean = false,
)

/**
 * Where the Changes list comes from (`ChatChangedFiles.source`, `use-chat-changed-files.ts`): git's
 * uncommitted files this chat touched, or every file it touched when the folder is no repository.
 */
enum class ChangesSource { Git, Session }

/**
 * The files the chat changed; a quick chat has no Changes tab. "Discard all" shows only for a git
 * list on a link that may write ([canDiscard]); it waits while the turn runs ([turnActive]).
 */
@Immutable
data class ChangesUiState(
    val files: List<ChangedFile> = emptyList(),
    val hidden: Boolean = false,
    val source: ChangesSource = ChangesSource.Session,
    val canDiscard: Boolean = false,
    val turnActive: Boolean = false,
    val discarding: Boolean = false,
    /** The last discard failed with this message. */
    val discardError: String? = null,
) {
    val added: Int get() = files.sumOf { it.added }
    val removed: Int get() = files.sumOf { it.removed }
}

/** What the work rows and chrome ask of the app. They never touch the network or the editor. */
sealed interface WorkEvent {
    /** Open [path] in the editor, at [line] when known (tool card, diff header). */
    data class OpenFile(val path: String, val line: Int? = null) : WorkEvent

    /** A changed-file row or an edit step: open that file's full-screen diff. */
    data class OpenChangedFile(val path: String) : WorkEvent

    /** "Retry" on a failed step: send the turn's prompt again. */
    data object RetryTurn : WorkEvent

    /** "Ask <agent> to fix" on a failed step: send [text] as a follow-up. */
    data class AskToFix(val text: String) : WorkEvent

    /** The strip's Parent segment on a subagent's screen. */
    data object OpenParent : WorkEvent

    /** A subagent row: open its panel (the full-screen subagent sheet). */
    data class OpenSubagent(val toolCallId: String, val siblings: List<String>) : WorkEvent

    /** Confirmed "Stop agent?". */
    data class StopSubagent(val toolCallId: String) : WorkEvent

    /** The "Worked" line or a step: open the Work sheet on [tab]. The screen handles it. */
    data class OpenWork(val tab: WorkTab) : WorkEvent

    /** "Open in Git" on the Changes tab: the Files tab's git changes. */
    data object OpenGit : WorkEvent

    /** Confirmed "Discard all": revert every listed file (`discardFiles`, `POST /git/discard`). */
    data object DiscardAll : WorkEvent
}

/**
 * What every work row reads besides its own item: the clock, the agent's liveness, background
 * commands by tool call, and the agent's name. [ChatWorkScreen] provides it from its state; a
 * transcript that draws work rows elsewhere provides its own.
 *
 * [clock] ticks every second while a turn runs and is state of its own, so a tick redraws only what
 * shows a running time, not every row that reads the environment.
 */
@Stable
data class WorkEnvironment(
    val clock: LongState,
    val agentLive: Boolean = true,
    val canOpenFiles: Boolean = true,
    val backgroundByToolCall: Map<String, BackgroundCommand> = emptyMap(),
    val agentName: String? = null,
    val canReply: Boolean = true,
    val subagentLogos: Map<String, AgentLogoSpec> = emptyMap(),
    val onEvent: (WorkEvent) -> Unit = {},
) {
    /** An environment whose clock stands still. */
    constructor(nowMs: Long = 0, agentName: String? = null) : this(clock = mutableLongStateOf(nowMs), agentName = agentName)

    val nowMs: Long get() = clock.longValue
}

/**
 * Dynamic, not static: a static local would recompose the whole chat column under [ChatWorkScreen]
 * (transcript, every visible row, composer) when the environment changes. A dynamic one recomposes
 * only the rows that read it.
 */
val LocalWorkEnvironment = compositionLocalOf { WorkEnvironment() }

/** The environment a [ChatWorkUiState] implies. */
fun ChatWorkUiState.environment(clock: LongState = mutableLongStateOf(nowMs), onEvent: (WorkEvent) -> Unit): WorkEnvironment = WorkEnvironment(
    clock = clock,
    agentLive = agentLive,
    canOpenFiles = canOpenFiles,
    backgroundByToolCall = background.associate { it.command.toolCallId to it.command },
    agentName = agentName,
    canReply = canReply,
    subagentLogos = subagentLogos,
    onEvent = onEvent,
)

/** A transcript subagent's row state from its dispatch call (`SubagentRow.tsx:244-328`). */
fun subagentRowState(call: WorkToolCall, status: SubagentStatus, nowMs: Long, agentLogo: AgentLogoSpec? = null): SubagentRowState {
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
        agentLogo = agentLogo,
    )
}
