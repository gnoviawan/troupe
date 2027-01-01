package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.connectors.InstallOutcome
import dev.usetroupe.android.core.design.AgentLogoSpec

/** One agent row of the sheet (B1). */
@Immutable
data class AgentChoice(
    val id: String,
    val name: String,
    val group: AgentGroup = AgentGroup.Ready,
    /** The row's logo; with none to draw, the row shows the name's first letter. */
    val logo: AgentLogoSpec = AgentLogoSpec(templateId = null),
    /** A chat can be put on it from here. */
    val pickable: Boolean = group == AgentGroup.Ready,
)

/** Provider groups, in this order (`selector-model.ts` `AGENT_GROUPS`). */
enum class AgentGroup {
    Ready,

    /** On the computer, and nobody saved it there yet. */
    Setup,
    Install,
}

@Immutable
data class ModelChoice(
    val id: String,
    /** The agent's own name: what a screen reader says and the search looks in. */
    val name: String,
    val description: String? = null,
    /** The name on screen ([drawnModelNames]). */
    val drawn: String = name,
    /** The group the agent's own option puts it in. */
    val group: String? = null,
    /** The name of the effort it last ran with; null when nothing is remembered. */
    val lastEffort: String? = null,
    /** Whether there is something to set on it; null while nobody asked the agent and it can be asked. */
    val hasSettings: Boolean? = null,
)

/** A choice between values (Effort, Mode, Speed, ...), or a switch: a boolean option, or a choice between On and Off. */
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
    ) : ModelListState
}

/** A view of the model sheet over its root, or [Mode], which is a sheet of its own. */
@Immutable
sealed interface ModelSheetRoute {
    val key: String

    /** First in the path: the mode sheet is open and not the model sheet. */
    data object Mode : ModelSheetRoute {
        override val key = "mode"
    }

    /** What the picked model can be set to: its levels, then its other settings. */
    data object Model : ModelSheetRoute {
        override val key = "model"
    }

    /** The agents that could run a new chat although nobody saved them yet, and the way to all others. */
    data object MoreAgents : ModelSheetRoute {
        override val key = "more-agents"
    }

    /** The full list of an option too long for a segment. */
    @Immutable
    data class Option(val optionId: String) : ModelSheetRoute {
        override val key = "option:$optionId"
    }

    /** Over [Mode]: asks before a mode that never asks ([value] of [optionId]) is applied. */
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
    /** Muted words after the label in place of the effort, such as `next message` while a switch is armed. */
    val note: String? = null,
    val pending: Boolean = false,
    val enabled: Boolean = true,
    /** Every agent the host lists, installed or not. */
    val agents: List<AgentChoice> = emptyList(),
    val models: ModelListState = ModelListState.NoChoice,
    /** What the current model of [models] can be set to. */
    val settings: ModelSettings = ModelSettings.None,
    /** The mode the agent is in and the others it has; null while it offers none. */
    val mode: AgentOption.Choice? = null,
    val query: String = "",
    val sheetOpen: Boolean = false,
    val path: List<ModelSheetRoute> = emptyList(),
    /** No message sent yet. */
    val emptyChat: Boolean = false,
    /** Another agent takes over with the next message; null while the chat stays on [agentId]. */
    val armedId: String? = null,
    /** The account it runs on and what is left of it; null when the computer keeps no accounts for the agent. */
    val account: AccountUse? = null,
    /** The name of the computer the agent runs on. */
    val computer: String? = null,
    /** The newest things chats ran on, at most five. In a chat only those of its agent. */
    val recent: List<RecentPick> = emptyList(),
    val agentSettings: AgentSettings = AgentSettings(),
) {
    /** The agent the sheet shows as picked. */
    val pickedId: String get() = armedId ?: agentId

    val agent: AgentChoice? get() = agents.firstOrNull { it.id == agentId }
    val logo: AgentLogoSpec? get() = agentLogo ?: agent?.logo

    private val offered: ModelSettings.Offered? get() = settings as? ModelSettings.Offered

    /** All there is to set besides the model: the effort, the mode, then the other settings of the model. */
    val options: List<AgentOption> get() = listOfNotNull(offered?.effort, mode) + offered?.others.orEmpty()

    val effortLabel: String? get() = offered?.effort?.current?.name

    /** The current permission mode id. */
    val modeId: String? get() = mode?.value

    /** The current model, or null while no model is known. */
    val model: ModelChoice?
        get() = (models as? ModelListState.Loaded)?.let { list -> list.models.firstOrNull { it.id == list.currentModelId } }

    /** The current model's name, or null while no model is known. */
    val modelName: String? get() = model?.name
}

/** One queued prompt (`QueuedPrompt`). */
@Immutable
data class QueuedPrompt(
    val id: String,
    /** The one-line summary; empty falls back to the first attachment or `(queued message)`. */
    val summary: String,
    /** Edit shows only for text-only prompts. */
    val textOnly: Boolean = true,
    /** The whole prompt in display form, pill tokens included: what Edit puts back into the draft. */
    val editText: String = summary,
    /** Not in the queue yet: the chats it names are being read. It joins behind the others, so it cannot move or go first. */
    val reading: Boolean = false,
    /** It is not on its way, as after the app was closed. It waits for the person, ahead of the others. */
    val held: Boolean = false,
    /** [held], and the computer has not said yet whether it has the message. */
    val asking: Boolean = false,
    /** [held], and the computer cannot say whether it has the message. */
    val doubt: Boolean = false,
) {
    /** It is in the queue, so it can move there. */
    val waits: Boolean get() = !reading && !held
}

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
    /** The answer that is on its way. Without a connection it waits, for minutes if it must. */
    val sent: PermissionAnswer? = null,
    /** The plan the agent asks to start with, in its Markdown; null when it asks for something else. */
    val plan: String? = null,
    /** The agent's registry id, also of one the user made from it: it says what its modes mean ([isRiskyMode]). */
    val agentId: String? = null,
)

/** What a request was answered with: one of its options, or null, which cancels it. */
@Immutable
data class PermissionAnswer(val optionId: String?)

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
    /** `ChatErrorNotice`: the last turn failed (v2 `I1`). */
    @Immutable
    data class TurnError(
        val message: String,
        val title: String = "The agent stopped",
        val code: String? = null,
        val data: String? = null,
        val retryLabel: String = "Try again",
        val detailsOpen: Boolean = false,
        /** Off when the thing to do again is on the card of the request itself. */
        val canRetry: Boolean = true,
    ) : ComposerNotice {
        val hasDetails: Boolean get() = code != null || data != null
    }

    /** The chat stopped at its account's usage limit. */
    @Immutable
    data class Limit(
        val title: String,
        /** Which limit, on which account, and when it starts again. */
        val text: String,
        /** The way on, beside "Other agent"; null while there is none. */
        val way: LimitWay? = null,
        /** The chat restarts, or moves to another agent, so no way on is open now. */
        val busy: Boolean = false,
    ) : ComposerNotice {
        /** The words name an account, which can be an email. */
        override fun toString(): String = "Limit(way=$way, busy=$busy)"
    }

    /** `ChatStoppedNotice`: the chat is closed. */
    @Immutable
    data class Stopped(
        val reason: String = "Resume it to go on where it left off.",
        val primaryLabel: String = "Resume chat",
        val showNewChat: Boolean = true,
    ) : ComposerNotice
}

/** How a chat goes on after a usage limit. */
@Immutable
sealed interface LimitWay {
    /** On another account that has room. */
    @Immutable
    data class Account(val name: String) : LimitWay {
        override fun toString(): String = "Account"
    }

    /** It is on its way there. */
    @Immutable
    data class Moving(val name: String) : LimitWay {
        override fun toString(): String = "Moving"
    }

    /** The same message again: the limit is over, or nobody can say when it is. */
    data object Retry : LimitWay

    /** The account to go on with is signed out. */
    data object SignIn : LimitWay

    /** The chat is on its new account already, and only its agent has to open it again. */
    data object Reopen : LimitWay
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
    /** What is [selected] came with the question; the reader has not picked yet. */
    val preselected: Boolean = false,
) {
    val answered: Boolean get() = selected.isNotEmpty() || otherText.isNotBlank()
}

@Immutable
data class QuestionOption(val value: String, val label: String, val description: String? = null)

/** Sheets and dialogs the composer opens over the screen. */
@Immutable
sealed interface ComposerSheet {
    data object Add : ComposerSheet

    /** The whole command of the request [requestId], while that request waits. */
    @Immutable
    data class Command(val requestId: String) : ComposerSheet

    /** "Always allow" asks first: it names the scope the agent will stop asking about. */
    @Immutable
    data class ConfirmAlways(val requestId: String, val optionId: String, val label: String, val scope: String) : ComposerSheet

    /** All the messages that wait for the turn to end. */
    data object Queue : ComposerSheet

    /** All of the install request [requestId], while it waits. */
    @Immutable
    data class Install(val requestId: String) : ComposerSheet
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
    /** A message is on its way and no turn runs yet: Send spins, and the field stays open for the next one. */
    val sending: Boolean = false,
    /** An answer to a request is on its way: words typed now wait for it, in the field. */
    val answering: Boolean = false,
    val queue: List<QueuedPrompt> = emptyList(),
    val permission: PermissionRequest? = null,
    val notice: ComposerNotice? = null,
    val question: AgentQuestion? = null,
    /** An MCP form the agent waits on (v2 `D3`). */
    val elicitation: ElicitationForm? = null,
    /** A connector an agent asks to install. */
    val install: InstallAsk? = null,
    /** How the last install request ended, until it is put away. */
    val installOutcome: InstallOutcome? = null,
    val sheet: ComposerSheet? = null,
    /** The chat's agent, named by the Always allow confirm. */
    val agentName: String = "Agent",
    /** Set on a view-only link: this card replaces the composer, the queue and the decisions. */
    val viewOnly: ViewOnlyCard? = null,
    /** What the `+` sheet and the `@` and `/` menus offer. */
    val assist: ComposerAssist = ComposerAssist(),
    /** A sent message is back in the draft for Edit and resend (v2 G2): the card says so. */
    val editing: Boolean = false,
    /** The folder the agent works in, for the whole command. */
    val folder: String? = null,
    /** The project on the decision card; null in a quick chat. */
    val project: String? = null,
    /** A turn runs and the agent takes a message into it: [ComposerEvent.Steer] sends the draft there. */
    val canSteer: Boolean = false,
    /** The agent's context window; null until it reports one. */
    val context: ContextMeter? = null,
    /** One visit to the chat, by identity. It is another one when the composer turns to another chat, not when this one goes on under a new id. */
    val stay: Any? = null,
) {
    /** The agent waits for an answer. */
    val asks: Boolean get() = permission != null || question != null || elicitation != null || install != null

    /**
     * Send gives the answer that is waited for. Files cannot be an answer to a question, nor can words when it has
     * choices only: those go out as a message.
     */
    val answers: Boolean get() {
        val asked = question
        return when {
            permission != null -> true
            asked != null -> !asked.submitting && draft.attachments.isEmpty() && asked.steps.getOrNull(asked.index)?.allowFreeText == true
            else -> elicitation != null || install != null
        }
    }

    /** Steer stands beside Queue. Not under a request: the turn stands still until that is answered. */
    val offersSteer: Boolean get() = canSteer && !asks && !answering
    val placeholder: String get() = when {
        !enabled -> disabledPlaceholder
        permission?.plan != null -> PLAN_PLACEHOLDER
        answers -> if (permission == null && question != null) OWN_ANSWER_PLACEHOLDER else DECIDING_PLACEHOLDER
        busy -> QUEUE_PLACEHOLDER
        else -> "Message $agentName"
    }
    val sendMode: SendMode get() {
        val typed = !draft.isBlank && assist.local.adding.isEmpty()
        // Words that answer a request go out now. An empty field still offers Stop.
        return sendMode(busy = busy && !((answers || answering) && typed), hasDraft = typed, enabled = enabled, sending = sending || answering)
    }

    /** The `@` or `/` menu open above the composer, if any. */
    val menu: InlineMenu? get() = if (enabled) assist.inlineMenu(draft, picker) else null

    companion object {
        const val QUEUE_PLACEHOLDER = "Queue a message"
        const val DECIDING_PLACEHOLDER = "Or tell it what to do instead"
        const val PLAN_PLACEHOLDER = "Or say what to change"
        const val OWN_ANSWER_PLACEHOLDER = "Or write your own answer"
    }
}

/**
 * The composer's trailing action. [Queue] is Send while a turn runs; it draws Stop beside it, so a
 * running turn can always be stopped.
 */
enum class SendMode(val label: String, val enabled: Boolean) {
    SendDisabled("Send message", false),
    Send("Send message", true),
    Sending("Sending message", false),
    Queue("Queue message", true),
    Stop("Cancel turn", true),
}

/** `busy && !canSend` is Stop, `busy` with a draft is Queue (with Stop beside it), otherwise Send, or its spinner. */
fun sendMode(busy: Boolean, hasDraft: Boolean, enabled: Boolean, sending: Boolean): SendMode {
    val canSend = hasDraft && enabled
    return when {
        busy && !canSend -> SendMode.Stop
        busy -> SendMode.Queue
        sending -> SendMode.Sending
        canSend -> SendMode.Send
        else -> SendMode.SendDisabled
    }
}
