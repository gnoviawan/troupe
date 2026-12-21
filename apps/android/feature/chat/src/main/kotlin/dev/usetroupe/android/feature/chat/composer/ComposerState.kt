package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.AgentLogoSpec

/**
 * The composer draft. v1 is plain text with a selection; inline pills (skills, files, tools) come
 * later as anchored spans on top of [text], drawn by another [ComposerEditor].
 */
@Immutable
data class ComposerDraft(
    val text: String = "",
    val selectionStart: Int = text.length,
    val selectionEnd: Int = selectionStart,
) {
    /** What a send carries: the text with surrounding whitespace removed. */
    val sendableText: String get() = text.trim()
    val isBlank: Boolean get() = text.isBlank()

    /** [insert] at the selection, replacing it, with the caret after it. */
    fun insert(insert: String): ComposerDraft {
        val start = selectionStart.coerceIn(0, text.length)
        val end = selectionEnd.coerceIn(start, text.length)
        val next = text.substring(0, start) + insert + text.substring(end)
        val caret = start + insert.length
        return ComposerDraft(next, caret, caret)
    }

    /** [extra] appended after the draft on a new line (the queue's Edit). */
    fun appendBlock(extra: String): ComposerDraft {
        val next = if (text.isBlank()) extra else text.trimEnd() + "\n" + extra
        return ComposerDraft(next)
    }
}

/** One agent the picker can show (`AgentTab`). */
@Immutable
data class AgentChoice(
    val id: String,
    val name: String,
    val group: AgentGroup = AgentGroup.Ready,
    /** Models the agent offers, when known (the Providers row subtitle). */
    val modelCount: Int? = null,
    /** A short badge in the row's value slot (`badgeOf`). */
    val badge: String? = null,
    /** The row's logo; with none to draw, the row shows the name's first letter. */
    val logo: AgentLogoSpec = AgentLogoSpec(templateId = null),
)

/** Provider groups, in this order (`selector-model.ts` `AGENT_GROUPS`). */
enum class AgentGroup(val label: String) {
    Ready("Ready"),
    Setup("Needs setup"),
    Install("Install"),
}

@Immutable
data class ModelChoice(
    val id: String,
    val name: String,
    val description: String? = null,
    val favorite: Boolean = false,
)

/** A radio option of the agent (Effort, Mode, Context window, ...) or a toggle (Fast). */
@Immutable
sealed interface AgentOption {
    val id: String
    val label: String

    @Immutable
    data class Choice(
        override val id: String,
        override val label: String,
        val value: String,
        val choices: List<OptionChoice>,
        /** Mode rows: the value shows its [ModeKind] icon and the chip label. */
        val isMode: Boolean = false,
    ) : AgentOption {
        val current: OptionChoice? get() = choices.firstOrNull { it.value == value }
    }

    @Immutable
    data class Toggle(override val id: String, override val label: String, val checked: Boolean) : AgentOption
}

@Immutable
data class OptionChoice(
    val value: String,
    val name: String,
    val description: String? = null,
    val unavailable: Boolean = false,
)

/** What the model list below the provider row shows. */
@Immutable
sealed interface ModelListState {
    @Immutable
    data class Loading(val title: String = "Loading models\u2026") : ModelListState

    @Immutable
    data class Failed(val title: String, val detail: String? = null, val actions: List<String> = listOf("Try again")) :
        ModelListState

    /** The agent offers no model choice. */
    data object NoChoice : ModelListState

    /**
     * New chat, before Send: the host lists an agent's models only for a running session
     * (`models_update`, protocol.md §3.3), so the chat starts on the agent's default.
     */
    data object UntilStart : ModelListState

    @Immutable
    data class Loaded(
        val models: List<ModelChoice>,
        val currentModelId: String?,
        /** The list is from the last session after a failed refresh. */
        val staleError: String? = null,
    ) : ModelListState
}

/** A pushed view of the model sheet. */
@Immutable
sealed interface ModelSheetRoute {
    val key: String

    data object Providers : ModelSheetRoute {
        override val key = "providers"
    }

    @Immutable
    data class Option(val optionId: String) : ModelSheetRoute {
        override val key = "option:$optionId"
    }

    /** Asks before a risky mode ([value] of [optionId], `bypassPermissions`) is applied. */
    @Immutable
    data class ConfirmBypass(val optionId: String, val value: String) : ModelSheetRoute {
        override val key = "confirm:$optionId=$value"
    }
}

/**
 * The agent and model picker: the model chip in the toolbar and its sheet (`c-agent-picker`).
 */
@Immutable
data class ModelPickerState(
    val agentId: String,
    val agentName: String,
    /** The chip's logo; null falls back to [agentId]'s row in [agents]. */
    val agentLogo: AgentLogoSpec? = null,
    /** The pill label: the model name, `Loading model…`, `→ {armed}` or an error. */
    val label: String,
    val effortLabel: String? = null,
    /** The current permission mode id; the pill shows its icon unless it is the default. */
    val modeId: String? = null,
    val pending: Boolean = false,
    val enabled: Boolean = true,
    val agents: List<AgentChoice> = emptyList(),
    /** The agent whose models the sheet lists (another agent when browsing). */
    val viewingAgentId: String = agentId,
    val models: ModelListState = ModelListState.NoChoice,
    val options: List<AgentOption> = emptyList(),
    val query: String = "",
    val providerQuery: String = "",
    val sheetOpen: Boolean = false,
    val path: List<ModelSheetRoute> = emptyList(),
    /** No message sent yet: browsing another agent "starts this chat" on it, else it switches. */
    val emptyChat: Boolean = false,
) {
    val viewingAgent: AgentChoice? get() = agents.firstOrNull { it.id == viewingAgentId }
    val viewingName: String get() = viewingAgent?.name ?: agentName
    val logo: AgentLogoSpec? get() = agentLogo ?: agents.firstOrNull { it.id == agentId }?.logo
}

/** One queued prompt (`QueuedPrompt`). */
@Immutable
data class QueuedPrompt(
    val id: String,
    /** The one-line summary; empty falls back to the first attachment or `(queued message)`. */
    val summary: String,
    /** Edit shows only for text-only prompts. */
    val textOnly: Boolean = true,
)

/** A tool approval waiting on the user (`PermissionPrompt`). */
@Immutable
data class PermissionRequest(
    val requestId: String,
    /** `toolCall.title`, else the tool call id, else `this action`. */
    val toolTitle: String,
    val options: List<PermissionChoice>,
    /** Set when a sub-agent asks: its name and whether it runs in a worktree. */
    val subagent: AskingSubagent? = null,
)

@Immutable
data class AskingSubagent(val name: String, val title: String, val inWorktree: Boolean = false)

@Immutable
data class PermissionChoice(val optionId: String, val name: String, val kind: PermissionKind)

/** ACP `PermissionOptionKind`; unknown kinds render like a secondary allow without an icon. */
enum class PermissionKind { AllowOnce, AllowAlways, RejectOnce, RejectAlways, Other }

/** The band at the top of the card: one notice at a time (`ComposerDock`). */
@Immutable
sealed interface ComposerNotice {
    /** `ChatErrorNotice`: the last turn failed. */
    @Immutable
    data class TurnError(
        val message: String,
        val title: String = "The last turn did not finish.",
        val code: String? = null,
        val data: String? = null,
        val retryLabel: String = "Retry",
        val detailsOpen: Boolean = false,
    ) : ComposerNotice {
        val hasDetails: Boolean get() = code != null || data != null
    }

    /** `ChatStoppedNotice`: the chat is closed. */
    @Immutable
    data class Stopped(
        val reason: String = "Resume it to go on where it left off.",
        val primaryLabel: String = "Resume chat",
        val showNewChat: Boolean = true,
    ) : ComposerNotice
}

/** A structured agent question that replaces the composer (`AskUserQuestion` / `QuestionStepper`). */
@Immutable
data class AgentQuestion(
    val requestId: String,
    val steps: List<QuestionStep>,
    val index: Int = 0,
    val minimized: Boolean = false,
    val submitting: Boolean = false,
)

@Immutable
data class QuestionStep(
    val heading: String,
    val options: List<QuestionOption>,
    val multiSelect: Boolean = false,
    val allowFreeText: Boolean = false,
    val eyebrow: String? = null,
    val note: String? = null,
    val selected: Set<String> = emptySet(),
    val otherText: String = "",
    val skipped: Boolean = false,
) {
    val answered: Boolean get() = selected.isNotEmpty() || otherText.isNotBlank()
}

@Immutable
data class QuestionOption(val value: String, val label: String, val description: String? = null)

/** Sheets the composer opens over the screen. */
@Immutable
sealed interface ComposerSheet {
    data object Add : ComposerSheet
}

/**
 * Everything the chat composer draws. Plain immutable data: the wiring unit maps the session
 * layer onto it and [reduce]s the local UI events.
 */
@Immutable
data class ComposerUiState(
    val draft: ComposerDraft = ComposerDraft(),
    val picker: ModelPickerState,
    /** False while the chat is closed or restarting: the placeholder says why. */
    val enabled: Boolean = true,
    val disabledPlaceholder: String = "Composer unavailable",
    /** A turn is running: the beam shows and send turns into Stop (or Queue with a draft). */
    val busy: Boolean = false,
    /** A send is in flight: the editor dims and send is disabled. */
    val sending: Boolean = false,
    val queue: List<QueuedPrompt> = emptyList(),
    val queueExpanded: Boolean = false,
    val permission: PermissionRequest? = null,
    val notice: ComposerNotice? = null,
    val question: AgentQuestion? = null,
    val sheet: ComposerSheet? = null,
) {
    val placeholder: String get() = if (enabled) PLACEHOLDER else disabledPlaceholder
    val sendMode: SendMode get() = sendMode(busy = busy, hasDraft = !draft.isBlank, enabled = enabled, sending = sending)

    companion object {
        const val PLACEHOLDER = "Ask anything…"
    }
}

/** What the send button is right now (`ComposerSendButton`). */
enum class SendMode(val label: String, val enabled: Boolean) {
    SendDisabled("Send message", false),
    Send("Send message", true),
    Queue("Queue message", true),
    Stop("Cancel turn", true),
}

/** `busy && !canSend` is Stop, `busy` with a draft is Queue, otherwise Send. */
fun sendMode(busy: Boolean, hasDraft: Boolean, enabled: Boolean, sending: Boolean): SendMode {
    val canSend = hasDraft && enabled && !sending
    return when {
        busy && !canSend -> SendMode.Stop
        busy -> SendMode.Queue
        canSend -> SendMode.Send
        else -> SendMode.SendDisabled
    }
}
