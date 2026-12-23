package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.data.composer.PromptDraft
import dev.usetroupe.android.core.data.composer.SkillRef
import dev.usetroupe.android.core.data.composer.composePrompt
import dev.usetroupe.android.core.design.AgentLogoSpec

/**
 * The composer draft: plain text with a selection, plus what the `+` sheet and the `@` and `/`
 * menus added. [mentions] and [skills] are the picks whose `@path` or `/name` the text holds; a
 * send keeps only those still in the text ([prompt]).
 */
@Immutable
data class ComposerDraft(
    val text: String = "",
    val selectionStart: Int = text.length,
    val selectionEnd: Int = selectionStart,
    val attachments: List<PendingAttachment> = emptyList(),
    val mentions: List<FileMention> = emptyList(),
    val skills: List<SkillRef> = emptyList(),
) {
    /** Nothing to send: no text and no attachment. */
    val isBlank: Boolean get() = text.isBlank() && attachments.isEmpty()

    /** The caret, or null while a range is selected (no menu opens on a selection). */
    val caret: Int? get() = selectionEnd.takeIf { it == selectionStart }

    /** What a send carries, or null when there is nothing to send. */
    fun prompt(): OutgoingPrompt? = composePrompt(PromptDraft(text, attachments, mentions, skills))

    /** The text and caret after a typed or picked edit, everything else kept. */
    fun withText(text: String, selectionStart: Int = text.length, selectionEnd: Int = selectionStart): ComposerDraft =
        copy(text = text, selectionStart = selectionStart, selectionEnd = selectionEnd)

    /** [insert] at the selection, replacing it, with the caret after it. */
    fun insert(insert: String): ComposerDraft {
        val start = selectionStart.coerceIn(0, text.length)
        val end = selectionEnd.coerceIn(start, text.length)
        val caret = start + insert.length
        return withText(text.substring(0, start) + insert + text.substring(end), caret)
    }

    /** Dictated [words] at the selection, spaced from the word before (chat spec v2 H2). */
    fun insertDictation(words: String): ComposerDraft {
        val start = selectionStart.coerceIn(0, text.length)
        return insert(if (start > 0 && !text[start - 1].isWhitespace()) " $words" else words)
    }

    /** [extra] appended after the draft on a new line (the queue's Edit). */
    fun appendBlock(extra: String): ComposerDraft =
        withText(if (text.isBlank()) extra else text.trimEnd() + "\n" + extra)
}

/** One agent row of the sheet (B1). */
@Immutable
data class AgentChoice(
    val id: String,
    val name: String,
    val group: AgentGroup = AgentGroup.Ready,
    /** The row's logo; with none to draw, the row shows the name's first letter. */
    val logo: AgentLogoSpec = AgentLogoSpec(templateId = null),
)

/** Provider groups, in this order (`selector-model.ts` `AGENT_GROUPS`); [status] is the row's subtitle. */
enum class AgentGroup(val status: String?) {
    Ready(null),
    Setup("Needs setup"),
    Install("Not installed"),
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

/** A pushed view of the agent sheet (chat spec v2 flow B). */
@Immutable
sealed interface ModelSheetRoute {
    val key: String

    /** B2: the agent's models, with search. */
    data object Models : ModelSheetRoute {
        override val key = "models"
    }

    /** The agents that cannot start yet: those to set up, then those to install (desktop "More"). */
    data object MoreAgents : ModelSheetRoute {
        override val key = "more-agents"
    }

    /** B3 for the mode, or the full list of any option too long for a segment. */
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
 * The agent and model picker: the pill in the toolbar and its sheet (chat spec v2 flow B).
 */
@Immutable
data class ModelPickerState(
    val agentId: String,
    val agentName: String,
    /** The pill's logo; null falls back to [agentId]'s row in [agents]. */
    val agentLogo: AgentLogoSpec? = null,
    /** The pill label: the model name, `Loading model…`, `→ {armed}` or an error. */
    val label: String,
    val effortLabel: String? = null,
    /** Muted words after the label in place of the effort, such as `next message` while a switch is armed. */
    val note: String? = null,
    /** The current permission mode id; the pill shows its icon unless it is the default. */
    val modeId: String? = null,
    val pending: Boolean = false,
    val enabled: Boolean = true,
    /** Every agent the host lists, installed or not. */
    val agents: List<AgentChoice> = emptyList(),
    val models: ModelListState = ModelListState.NoChoice,
    val options: List<AgentOption> = emptyList(),
    val query: String = "",
    val sheetOpen: Boolean = false,
    val path: List<ModelSheetRoute> = emptyList(),
    /** No message sent yet. */
    val emptyChat: Boolean = false,
) {
    val agent: AgentChoice? get() = agents.firstOrNull { it.id == agentId }
    val logo: AgentLogoSpec? get() = agentLogo ?: agent?.logo

    /** The current model's name, or null while no model is known. */
    val modelName: String?
        get() = (models as? ModelListState.Loaded)?.let { list -> list.models.firstOrNull { it.id == list.currentModelId }?.name }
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

/** A tool approval waiting on the user (`PermissionPrompt`), drawn as the decision card. */
@Immutable
data class PermissionRequest(
    val requestId: String,
    /** `toolCall.title`, else the tool call id, else `this action`. */
    val toolTitle: String,
    val options: List<PermissionChoice>,
    /** Set when a sub-agent asks: its name and whether it runs in a worktree. */
    val subagent: AskingSubagent? = null,
    /** What the tool does, from ACP `ToolKind`: it picks the card's question and glyph. */
    val tool: DecisionTool = DecisionTool.Other,
    /** Who is paused: the chat's agent name. */
    val agentName: String = "The agent",
)

/** The decision card's question per ACP `ToolKind` (`crates/troupe-protocol` `ToolKind`). */
enum class DecisionTool(val question: String) {
    Command("Run this command?"),
    Edit("Edit this file?"),
    Delete("Delete this file?"),
    Move("Move this file?"),
    Fetch("Open this page?"),
    Other("Allow this action?"),

    /** The host's browser ticket (`acp/host_ticket.rs`): v2 `D4` browser consent. */
    Browser("Open a browser on this computer?"),
}

@Immutable
data class AskingSubagent(val name: String, val title: String, val inWorktree: Boolean = false)

@Immutable
data class PermissionChoice(val optionId: String, val name: String, val kind: PermissionKind)

/** ACP `PermissionOptionKind`; unknown kinds render like a secondary allow without an icon. */
enum class PermissionKind { AllowOnce, AllowAlways, RejectOnce, RejectAlways, Other }

/** The band at the top of the card: one notice at a time (`ComposerDock`). */
@Immutable
sealed interface ComposerNotice {
    /** `ChatErrorNotice`: the last turn failed (v2 `I1`), or hit a usage limit (v2 `I3`). */
    @Immutable
    data class TurnError(
        val message: String,
        val title: String = "The agent stopped with an error",
        val code: String? = null,
        val data: String? = null,
        val retryLabel: String = "Retry",
        val detailsOpen: Boolean = false,
        /** `agent_error.providerCode` (`acp/events.rs` `AgentErrorEvent`). */
        val providerCode: String? = null,
    ) : ComposerNotice {
        val hasDetails: Boolean get() = code != null || data != null

        /** The provider's quota or session limit stopped the turn (`provider_quota_exceeded`, `provider_session_limit`). */
        val limitReached: Boolean get() = providerCode == "provider_quota_exceeded" || providerCode == "provider_session_limit"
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

/** Sheets and dialogs the composer opens over the screen. */
@Immutable
sealed interface ComposerSheet {
    data object Add : ComposerSheet

    /** "Always allow" asks first: it names the scope the agent will stop asking about. */
    @Immutable
    data class ConfirmAlways(val requestId: String, val optionId: String, val label: String, val scope: String) : ComposerSheet
}

/**
 * THIS phone's request to make changes on a view-only link (`lib/device-changes-request.ts`
 * `DeviceChangesStatus`). The card in the composer slot reads it.
 */
@Immutable
sealed interface ChangesRequest {
    /** The host does not take requests from this device: the card only explains. */
    data object Unavailable : ChangesRequest
    data object Available : ChangesRequest
    data object Asking : ChangesRequest

    /** [code] is the six-digit code the owner checks on the computer; null while unknown. */
    @Immutable
    data class Requested(val code: String?) : ChangesRequest

    /** [canAskAgain] is false when the refusal will not lift by asking (the host or an admin made it view only). */
    @Immutable
    data class Refused(val reason: String, val canAskAgain: Boolean = true) : ChangesRequest
}

/** The view-only card that replaces the composer (mockup `c-view-only`). */
@Immutable
data class ViewOnlyCard(val hostName: String, val request: ChangesRequest = ChangesRequest.Available)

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
    /** A turn is running: Stop shows, and a draft goes to the queue. */
    val busy: Boolean = false,
    /** A send is in flight: the editor dims and send is disabled. */
    val sending: Boolean = false,
    val queue: List<QueuedPrompt> = emptyList(),
    val permission: PermissionRequest? = null,
    val notice: ComposerNotice? = null,
    val question: AgentQuestion? = null,
    /** An MCP form the agent waits on (v2 `D3`). */
    val elicitation: ElicitationForm? = null,
    val sheet: ComposerSheet? = null,
    /** The chat's agent, named by the Always allow confirm. */
    val agentName: String = "Agent",
    /** Set on a view-only link: this card replaces the composer, the queue and the decisions. */
    val viewOnly: ViewOnlyCard? = null,
    /** What the `+` sheet and the `@` and `/` menus offer. */
    val assist: ComposerAssist = ComposerAssist(),
    /** The link is reconnecting: the connection banner shows and sends wait for it (v2 `I2`). */
    val reconnecting: Boolean = false,
    /** A sent message is back in the draft for Edit and resend (v2 G2): the card says so. */
    val editing: Boolean = false,
) {
    val placeholder: String get() = when {
        !enabled -> disabledPlaceholder
        reconnecting -> RECONNECTING_PLACEHOLDER
        permission != null || elicitation != null -> DECIDING_PLACEHOLDER
        question?.steps?.getOrNull(question.index)?.allowFreeText == true -> OWN_ANSWER_PLACEHOLDER
        busy -> QUEUE_PLACEHOLDER
        else -> PLACEHOLDER
    }
    val sendMode: SendMode get() = sendMode(busy = busy, hasDraft = !draft.isBlank, enabled = enabled, sending = sending)

    /** The `@` or `/` menu open above the composer, if any. */
    val menu: InlineMenu? get() = if (enabled) assist.inlineMenu(draft, picker) else null

    companion object {
        const val PLACEHOLDER = "Ask anything…"
        const val QUEUE_PLACEHOLDER = "Steer or queue a message"
        const val DECIDING_PLACEHOLDER = "Or tell it what to do instead"
        const val OWN_ANSWER_PLACEHOLDER = "Or type your own answer"
        const val RECONNECTING_PLACEHOLDER = "Messages send when back online"
    }
}

/**
 * The composer's trailing action. [Queue] draws Stop beside it, so a running turn can always be
 * stopped (mockup `c-queue`); [Stop] alone is the round Stop of `chat-working`.
 */
enum class SendMode(val label: String, val enabled: Boolean) {
    SendDisabled("Send message", false),
    Send("Send message", true),
    Queue("Queue message", true),
    Stop("Cancel turn", true),
}

/** `busy && !canSend` is Stop, `busy` with a draft is Queue (with Stop beside it), otherwise Send. */
fun sendMode(busy: Boolean, hasDraft: Boolean, enabled: Boolean, sending: Boolean): SendMode {
    val canSend = hasDraft && enabled && !sending
    return when {
        busy && !canSend -> SendMode.Stop
        busy -> SendMode.Queue
        canSend -> SendMode.Send
        else -> SendMode.SendDisabled
    }
}
