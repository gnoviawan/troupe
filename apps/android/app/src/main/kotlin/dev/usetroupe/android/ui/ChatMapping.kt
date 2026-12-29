package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.promptCopyText
import dev.usetroupe.android.core.data.composer.promptTitleText
import dev.usetroupe.android.core.data.domain.AgentCatalog
import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.ElicitationAsk
import dev.usetroupe.android.core.data.domain.ElicitationCard
import dev.usetroupe.android.core.data.domain.FormFieldKind
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.data.domain.isUsageLimit
import dev.usetroupe.android.core.data.domain.effortNames
import dev.usetroupe.android.core.data.domain.modeState
import dev.usetroupe.android.core.data.domain.modelGroups
import dev.usetroupe.android.core.data.domain.modelSettings
import dev.usetroupe.android.core.data.domain.spliced
import dev.usetroupe.android.core.data.domain.switchValues
import dev.usetroupe.android.core.data.session.ModelUse
import dev.usetroupe.android.core.data.session.lastEfforts
import dev.usetroupe.android.core.design.AgentBrand
import dev.usetroupe.android.core.design.AgentLogoOverride
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.parseAgentBrand
import dev.usetroupe.android.core.model.AgentBrandColor
import dev.usetroupe.android.core.model.ConfigOptionCategory
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionModeState
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.drafts.Outbox
import dev.usetroupe.android.feature.chat.composer.AgentChoice
import dev.usetroupe.android.feature.chat.composer.AgentSettings
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.AgentQuestion
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.DecisionTool
import dev.usetroupe.android.feature.chat.composer.ElicitationForm
import dev.usetroupe.android.feature.chat.composer.FieldKind
import dev.usetroupe.android.feature.chat.composer.FieldValue
import dev.usetroupe.android.feature.chat.composer.FormFieldUi
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.ModelChoice
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.ModelSettings
import dev.usetroupe.android.feature.chat.composer.OptionChoice
import dev.usetroupe.android.feature.chat.composer.RecentPick
import dev.usetroupe.android.feature.chat.composer.PermissionChoice
import dev.usetroupe.android.feature.chat.composer.PermissionKind
import dev.usetroupe.android.feature.chat.composer.PermissionRequest
import dev.usetroupe.android.feature.chat.composer.QuestionOption as UiQuestionOption
import dev.usetroupe.android.feature.chat.composer.QuestionStep
import dev.usetroupe.android.feature.chat.composer.preselect
import dev.usetroupe.android.feature.chat.composer.QueuedPrompt as UiQueuedPrompt
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.EmptyHero
import dev.usetroupe.android.feature.chat.transcript.OlderHistory
import dev.usetroupe.android.feature.chat.transcript.OlderHistoryPhase
import dev.usetroupe.android.feature.chat.transcript.Thinking
import dev.usetroupe.android.feature.chat.transcript.ThinkingStep
import dev.usetroupe.android.feature.chat.transcript.TranscriptAgent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import dev.usetroupe.android.feature.chat.transcript.withRetry
import dev.usetroupe.android.feature.chat.transcript.withoutIcons
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.HostsLogic
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

/**
 * Pure projections of W2's transcript, prompt and picker state onto the F3a transcript and F4
 * composer/launcher contracts.
 */
object ChatMapping {
    /** The id the composer's Mode row uses; the host's mode list is not a config option. */
    const val MODE_OPTION_ID = "mode"

    /** Where opening a chat stands before the model exists. */
    sealed interface Opening {
        data object Loading : Opening

        data class Failed(val message: String) : Opening

        data object Open : Opening
    }

    /**
     * The transcript screen's state. [agent] names the thinking row and marks a reply's quote;
     * [canWrite] (`ShellMapping.canWrite`) is false on a view-only link, which hides Retry and Edit
     * as a running turn does; [chatTitle] seeds the error screen's new-chat draft; [agentNames]
     * names the agents of a switch divider by stored config id. While a card over the field speaks of the
     * last turn ([cardOnTurn]), what to do next is on that card, so no icons stand under the turn.
     */
    fun transcript(
        model: TranscriptModel?,
        opening: Opening,
        olderPhase: OlderHistoryPhase,
        projectName: String?,
        quick: Boolean,
        projection: WorkProjection? = null,
        agent: TranscriptAgent? = null,
        canWrite: Boolean = false,
        chatTitle: String? = null,
        agentNames: Map<String, String> = emptyMap(),
        cardOnTurn: Boolean = false,
    ): ChatTranscriptUiState {
        val hero = EmptyHero(projectName = projectName, quick = quick)
        val phase = when {
            opening is Opening.Failed -> ChatPhase.RestoreFailed(opening.message)
            model == null || opening == Opening.Loading -> ChatPhase.Restoring
            model.gone -> ChatPhase.SessionGone
            else -> ChatPhase.Ready
        }
        val lastPrompt = model?.items?.lastOrNull { it is TranscriptItem.UserMessage && !it.spliced && !it.steered } as? TranscriptItem.UserMessage
        val draft = newChatDraft(chatTitle ?: model?.title, lastPrompt?.text)
        if (model == null) return ChatTranscriptUiState(phase = phase, hero = hero, agent = agent, newChatDraft = draft)
        val thinking = thinking(model)
        val writable = canWrite && !model.busy
        val retryable = writable && lastPrompt != null && (lastPrompt.text.isNotBlank() || lastPrompt.attachments.isNotEmpty())
        val all = WorkMapping.rows(model, projection ?: WorkMapping.project(model), agentNames::get)
        val steered = model.items.mapNotNullTo(HashSet()) { item -> item.key.takeIf { item is TranscriptItem.UserMessage && item.steered } }
        val lastPromptRow = all.indexOfLast { it is TranscriptRow.User && it.key !in steered }
        // A summary-only handoff turn has no prompt row: it starts at the switch divider.
        val turnStart = all.indexOfLast { it is TranscriptRow.User || it is TranscriptRow.AgentSwitch }
        // Before the first output the turn's rows are an empty work header and caret: the thinking row stands in.
        val shown = if (thinking != null && turnStart >= 0) all.take(turnStart + 1) else all
        // Retry sends the last prompt again, so only a reply to that prompt offers it.
        val rows = shown.mapIndexed { index, row ->
            val offered = when {
                (row is TranscriptRow.Assistant && row.lastReply) || row is TranscriptRow.AgentWork -> row.withRetry(retryable && index > lastPromptRow)
                // The last prompt's own menu offers "Retry from here" (v2 G1): the same resend.
                row is TranscriptRow.User && index == lastPromptRow -> row.copy(retryOffered = retryable)
                else -> row
            }
            if (cardOnTurn && index > lastPromptRow) offered.withoutIcons() else offered
        }
        return ChatTranscriptUiState(
            phase = phase,
            rows = rows,
            runningIndicator = model.busy,
            olderHistory = OlderHistory(phase = olderPhase, atHead = !model.canLoadOlder),
            hero = hero,
            notesEnabled = false,
            // Paths in replies open the file viewer (`FilesRoute.FileView`), resolved against the chat's folder.
            filePathLinks = true,
            editEnabled = writable,
            agent = agent,
            thinking = thinking,
            newChatDraft = draft,
        )
    }

    /**
     * [state] with [pending], the message the host has not echoed yet: the last row until its echo
     * has the same key, with what it waits for under it ([linked] is false while that is the
     * connection, [connectorsLate] while a start waits long for the list of connectors). [startKey] is
     * the key of the prompt that started this chat: nothing is older.
     */
    fun sending(state: ChatTranscriptUiState, pending: PendingSend?, linked: Boolean, startKey: String?, connectorsLate: Boolean = false): ChatTranscriptUiState {
        if (state.phase != ChatPhase.Ready) return state
        val shown = if (pending == null) state else state.withPending(pending, thinking(pending, linked, connectorsLate))
        val started = startKey != null && shown.rows.firstOrNull()?.key == startKey
        return if (started && !shown.olderHistory.atHead) shown.copy(olderHistory = shown.olderHistory.copy(atHead = true)) else shown
    }

    private fun ChatTranscriptUiState.withPending(pending: PendingSend, waits: Thinking): ChatTranscriptUiState {
        val unsent = rows.none { it.key == pending.key }
        // The message is about to be the last one, so nothing before it can be edited or tried again.
        val still = rows.map { it.withRetry(false) }
        return copy(
            rows = if (unsent) still + pending.row() else still,
            thinking = if (unsent) waits else thinking,
            editEnabled = false,
        )
    }

    private fun PendingSend.row() = TranscriptRow.User(key, turnId.value, text, pending = true, attachments = attachments)

    /** What a message the host has not echoed waits for. */
    private fun thinking(send: PendingSend, linked: Boolean, connectorsLate: Boolean): Thinking {
        val stage = send.stage
        return when {
            !linked -> Thinking(null, ThinkingStep.Connecting)
            stage is PendingSend.Stage.Starting -> Thinking(null, if (connectorsLate) ThinkingStep.ReadingConnectors else ThinkingStep.StartingAgent(stage.agent))
            stage is PendingSend.Stage.Sent -> Thinking(stage.atMs)
            else -> Thinking(null, ThinkingStep.ReadingChats)
        }
    }

    /**
     * The thinking row (mockup `c-thinking`): the open turn has its prompt (`user_prompt`) and
     * nothing after it yet but empty text. The first reply text, thought, tool call or permission,
     * and a request that waits for an answer, ends it. Its time counts from the prompt's arrival.
     */
    fun thinking(model: TranscriptModel): Thinking? {
        if (model.runState != RunState.Running || model.waitsForAnswer) return null
        val turn = model.lastTurn ?: return null
        val prompt = turn.items.firstOrNull() as? TranscriptItem.UserMessage ?: return null
        val answered = turn.items.drop(1).any { item ->
            when (item) {
                is TranscriptItem.AssistantText -> item.text.isNotBlank()
                is TranscriptItem.Thought -> item.text.isNotBlank()
                is TranscriptItem.UserMessage -> false
                else -> true
            }
        }
        return if (answered) null else Thinking(prompt.atMs.takeIf { it > 0 })
    }

    /**
     * What "Start a new chat with this context" opens the composer with. Nothing on the wire carries a
     * chat's context into another, so the draft quotes this chat's title and its last prompt for
     * the user to send or edit.
     */
    fun newChatDraft(title: String?, lastPrompt: String?): String? {
        val name = title?.let(::promptTitleText)?.trim()?.ifEmpty { null }
        val prompt = lastPrompt?.let(::promptCopyText)?.trim()?.ifEmpty { null }
        if (name == null && prompt == null) return null
        return buildString {
            append("Pick up from the chat")
            if (name != null) append(" \"").append(name).append('"')
            append('.')
            if (prompt != null) {
                append(" Its last prompt was:\n\n")
                append(prompt.lines().joinToString("\n") { "> $it" })
            }
            append("\n\n")
        }
    }

    fun permissionKind(kind: PermissionOptionKind): PermissionKind = when (kind.value) {
        "allow_once" -> PermissionKind.AllowOnce
        "allow_always" -> PermissionKind.AllowAlways
        "reject_once" -> PermissionKind.RejectOnce
        "reject_always" -> PermissionKind.RejectAlways
        else -> PermissionKind.Other
    }

    /** The decision card for [card]; [agentName] is who is paused (`PermissionRequested`, `SessionEvents.kt`), [agentId] its registry id. */
    fun permission(card: PermissionCard, agentName: String = "The agent", agentId: String? = null): PermissionRequest = PermissionRequest(
        requestId = card.requestId,
        toolTitle = card.title.ifBlank { card.toolCallId ?: "this action" },
        options = card.options.map { PermissionChoice(it.optionId, it.name, permissionKind(it.kind)) },
        tool = if (card.isHostTicket) DecisionTool.Browser else decisionTool(card.kind),
        agentName = agentName,
        plan = card.plan,
        agentId = agentId,
    )

    /**
     * The view-only card from this device's request to make changes (`device-changes-request.ts`).
     * No request state (a paired view-only device, or one the host will not take asks from) only
     * explains; an approval lands as a writable link, so until then the card stays as it was.
     */
    fun viewOnly(changes: DeviceChangesBannerUi?, fallbackHost: String): ViewOnlyCard {
        val host = changes?.hostName ?: fallbackHost
        val request = when (changes?.status) {
            ChangesRequestStatus.Available -> ChangesRequest.Available
            ChangesRequestStatus.Asking -> ChangesRequest.Asking
            ChangesRequestStatus.Requested -> ChangesRequest.Requested(changes.code)
            ChangesRequestStatus.Refused -> ChangesRequest.Refused(
                reason = HostsLogic.changesStatusLine(ChangesRequestStatus.Refused, changes.refusal, host),
                canAskAgain = changes.canAsk,
            )
            ChangesRequestStatus.Approved, ChangesRequestStatus.None, null -> ChangesRequest.Unavailable
        }
        return ViewOnlyCard(hostName = host, request = request)
    }

    /** ACP `ToolKind` (`WireNames.kt`) to the card's question. */
    fun decisionTool(kind: ToolKind): DecisionTool = when (kind) {
        ToolKind.Execute -> DecisionTool.Command
        ToolKind.Edit -> DecisionTool.Edit
        ToolKind.Delete -> DecisionTool.Delete
        ToolKind.Move -> DecisionTool.Move
        ToolKind.Fetch -> DecisionTool.Fetch
        else -> DecisionTool.Other
    }

    /**
     * An agent question as the composer's question panel draws it: one step, since a
     * `question_request` carries one question (`AskUserQuestion.tsx` renders it as a one-step
     * stepper). The panel reads a "(Recommended)" label suffix itself. A single choice comes with a pick.
     */
    fun question(card: QuestionCard): AgentQuestion = AgentQuestion(
        requestId = card.questionId,
        steps = listOf(
            QuestionStep(
                heading = card.question,
                options = card.options.map { UiQuestionOption(it.value, it.label, it.description) },
                multiSelect = card.multiSelect,
                allowFreeText = card.allowFreeText,
            ).preselect(),
        ),
    )

    /**
     * An MCP elicitation as the composer's form card draws it (`events.rs` `ElicitationRequestEvent`).
     * A field kind this client does not know falls back to a text field.
     */
    fun elicitation(card: ElicitationCard): ElicitationForm = when (val ask = card.ask) {
        is ElicitationAsk.Url -> ElicitationForm(requestId = card.requestId, message = card.message, url = ask.url)
        is ElicitationAsk.Form -> ElicitationForm(
            requestId = card.requestId,
            message = card.message,
            fields = ask.fields.map { field ->
                FormFieldUi(
                    name = field.name,
                    label = field.label,
                    kind = when (field.kind) {
                        FormFieldKind.Number -> FieldKind.Number
                        FormFieldKind.Integer -> FieldKind.Integer
                        FormFieldKind.Bool -> FieldKind.Bool
                        FormFieldKind.Choice -> FieldKind.Choice
                        FormFieldKind.MultiChoice -> FieldKind.MultiChoice
                        FormFieldKind.Text, FormFieldKind.Unknown -> FieldKind.Text
                    },
                    required = field.required,
                    description = field.description,
                    options = field.options.map { UiQuestionOption(it.value, it.label, it.description) },
                )
            },
        )
    }

    /**
     * The accepted answer: a JSON object keyed by field name, each value typed per its kind, with
     * unanswered optional fields left out (`ElicitationPrompt.tsx` `submit`). A yes/no field the
     * user never touched goes back as false only when it is required.
     */
    fun elicitationContent(form: ElicitationForm): JsonObject = buildMap<String, JsonElement> {
        for (field in form.fields) {
            val value = form.values[field.name]
            val json: JsonElement? = when (value) {
                null -> if (field.kind == FieldKind.Bool && field.required) JsonPrimitive(false) else null
                is FieldValue.Flag -> JsonPrimitive(value.on)
                is FieldValue.Typed -> value.text.trim().takeIf { it.isNotEmpty() }?.let { text ->
                    when (field.kind) {
                        FieldKind.Number -> text.toDoubleOrNull()?.let { JsonPrimitive(it) }
                        FieldKind.Integer -> text.toLongOrNull()?.let { JsonPrimitive(it) }
                        else -> JsonPrimitive(text)
                    }
                }
                is FieldValue.Picks -> when {
                    value.values.isEmpty() -> null
                    field.kind == FieldKind.MultiChoice -> JsonArray(value.values.map { JsonPrimitive(it) })
                    else -> JsonPrimitive(value.values.first())
                }
            }
            if (json != null) put(field.name, json)
        }
    }.let(::JsonObject)

    /** The failed turn's card: its own error, else a refused send. A usage limit has another card ([UsageWords.limit]). */
    fun notice(model: TranscriptModel?, prompt: PromptState): ComposerNotice? {
        val turnError = model?.lastError?.takeIf { model.runState == RunState.Failed }
        if (turnError != null) {
            if (isUsageLimit(turnError)) return null
            return ComposerNotice.TurnError(
                message = turnError.message,
                code = turnError.code?.toString(),
                data = turnError.providerCode,
            )
        }
        // What nobody refused is asked about ([Outbox]), and its row says so.
        val sendError = prompt.lastError?.takeUnless { it.unsure } ?: return null
        val notice = ComposerNotice.TurnError(message = sendError.message, code = sendError.code)
        return if (sendError.queued) notice.copy(title = ChatViewModel.SEND_FAILED, canRetry = false) else notice
    }

    /** The queue of [prompt] between what is [held] because it is not on its way and the messages whose named chats are still being read. */
    fun queue(prompt: PromptState, reading: List<QueuedPrompt>, held: List<Outbox.Message> = emptyList()): List<UiQueuedPrompt> =
        held.map { it.row() } + prompt.queued.map { it.row() } + reading.map { it.row(reading = true) }

    private fun Outbox.Message.row(): UiQueuedPrompt {
        val asking = wait == Outbox.Wait.Computer
        val textOnly = draft.attachments.isEmpty()
        val row = prompt?.let { QueuedPrompt(id, it.text, createdAt = 0, blocks = it.blocks).row() } ?: UiQueuedPrompt(id, summary = draft.readableText())
        return row.copy(textOnly = textOnly && !asking, editText = draft.displayText(), held = true, asking = asking, doubt = wait == Outbox.Wait.Doubt)
    }

    private fun QueuedPrompt.row(reading: Boolean = false) =
        UiQueuedPrompt(id = id, summary = preview, textOnly = textOnly, editText = displayText, reading = reading)

    /**
     * `selector-model.ts` `agentGroup`: an agent the host has not installed is Install; an
     * installed one the user has saved no config for is Needs setup, unless it is [currentKey]
     * (the launcher can hold one before its config is saved); the rest are Ready. A catalog agent
     * the host could start through npx is not Ready until it is saved, so a busy registry does
     * not bury the user's own agents.
     */
    fun group(entry: ComposerAgentEntry, currentKey: String?): AgentGroup = when {
        entry.status != AgentStatus.Ready -> AgentGroup.Install
        !entry.stored && entry.configId != currentKey -> AgentGroup.Setup
        else -> AgentGroup.Ready
    }

    fun agents(entries: List<ComposerAgentEntry>, currentKey: String?): List<AgentChoice> =
        entries.map { AgentChoice(id = it.configId, name = it.name, group = group(it, currentKey), logo = logo(it)) }

    /** The row's logo inputs (`EntryGlyph`): the stored config's icon, the registry id, the host overlay. */
    fun logo(entry: ComposerAgentEntry): AgentLogoSpec = AgentLogoSpec(
        templateId = entry.templateId,
        customSvg = entry.config?.icon,
        host = entry.hostOverride?.let { override ->
            AgentLogoOverride(icon = override.icon, brand = override.brandColor?.let(::brand))
        },
    )

    /** `troupe_overlay.rs` `AgentBrandColor`: the gradient is `{ light: [a, b], dark: [a, b] }`. */
    private fun brand(color: AgentBrandColor): AgentBrand? {
        val gradient = color.gradient as? JsonObject
        fun stops(key: String) = (gradient?.get(key) as? JsonArray)?.map { (it as? JsonPrimitive)?.contentOrNull.orEmpty() }
        return parseAgentBrand(color.light, color.dark, stops("light"), stops("dark"))
    }

    /**
     * The chat's picker: the live controls of [controls] on the agent the chat runs, and that
     * agent's logo for the chip. The mode and the settings of the current model are in the agent's
     * own ids and values. Navigation fields stay at their defaults; the ViewModel keeps its own.
     */
    fun picker(
        agentKey: String,
        agentName: String,
        controls: SessionControls,
        entries: List<ComposerAgentEntry>,
        enabled: Boolean,
        emptyChat: Boolean,
        /** What is known of all the models of the agent. */
        catalog: AgentCatalog? = null,
        /** What chats ran with on this computer, the newest first. */
        uses: List<ModelUse> = emptyList(),
        /** Whether the agent can be asked here what a model can be set to. */
        canAsk: Boolean = true,
    ): ModelPickerState {
        val choices = controls.modelChoices
        val drawn = controls.drawnNames(catalog?.effortNames.orEmpty())
        val groups = controls.modelGroups
        val lastEfforts = uses.lastEfforts(agentKey)
        val current = controls.currentModelId
        val asksInVain = !canAsk || catalog?.setsEffortItself == true && !catalog.hasOthers
        fun hasSettings(model: String): Boolean? =
            (controls.modelSettings.takeIf { model == current && !controls.settingsUnknown } ?: catalog?.settingsOf(model)?.options)?.isNotEmpty() ?: if (asksInVain) false else null
        val models = if (choices.isEmpty()) {
            ModelListState.NoChoice
        } else {
            val about = controls.models?.availableModels?.associate { it.modelId to it.description }
                ?: controls.modelOption?.flatOptions.orEmpty().associate { it.value to it.description }
            val rows = choices.map { (id, name) -> ModelChoice(id, name, about[id]?.trim()?.ifEmpty { null }, drawn[id] ?: name, groups[id], lastEfforts[id], hasSettings(id)) }
            ModelListState.Loaded(rows, current)
        }
        val own = if (controls.settingsUnknown) ModelSettings.Unknown() else settings(controls.modelSettings)
        return ModelPickerState(
            agentId = agentKey,
            agentName = agentName,
            agentLogo = entries.firstOrNull { it.configId == agentKey }?.let(::logo),
            label = drawn[current] ?: agentName,
            enabled = enabled,
            agents = agents(entries, agentKey),
            models = models,
            settings = own,
            mode = controls.modeState?.let(::mode),
            emptyChat = emptyChat,
            recent = uses.take(MAX_RECENT).map { use -> RecentPick(use.agentId, use.modelId, use.name, use.effortValue?.let { OptionChoice(it, use.effort ?: it) }) },
            agentSettings = AgentSettings(
                setsEffortItself = catalog?.setsEffortItself == true && controls.effortNames.isEmpty(),
                hasOthers = catalog?.hasOthers == true || (own as? ModelSettings.Offered)?.others.orEmpty().isNotEmpty(),
            ),
        )
    }

    private const val MAX_RECENT = 5

    private fun mode(modes: SessionModeState) = AgentOption.Choice(
        id = MODE_OPTION_ID,
        label = "Mode",
        value = modes.currentModeId,
        choices = modes.availableModes.map { OptionChoice(it.id, it.name, it.description) },
        isMode = true,
    )

    /** [options] of one model, under the agent's names. Only the effort has one name for every agent. */
    fun settings(options: List<SessionConfigOption>): ModelSettings {
        val (efforts, others) = options.partition { it.category == ConfigOptionCategory.ThoughtLevel }
        return ModelSettings.of(efforts.firstOrNull()?.let { choice(it, EFFORT_LABEL) }, others.map { it.switch() ?: choice(it, it.name) })
    }

    private fun SessionConfigOption.switch(): AgentOption.Toggle? = switchValues?.let { (on) -> AgentOption.Toggle(id, name, checked = currentValue == on) }

    private fun choice(option: SessionConfigOption, label: String) = AgentOption.Choice(
        id = option.id,
        label = label,
        value = (option.currentValue as? JsonPrimitive)?.contentOrNull.orEmpty(),
        choices = option.flatOptions.map { OptionChoice(it.value, it.name, it.description) },
    )

    private const val EFFORT_LABEL = "Effort"

    /**
     * The launcher banner for an agent that cannot start yet (`launcher/banners.tsx`). This client
     * installs neither agents nor runtimes, so those banners say where to do it instead of offering
     * an Install button.
     */
    fun banner(entry: ComposerAgentEntry?): LauncherBanner? = when {
        entry == null -> null
        entry.ready -> null
        entry.status == AgentStatus.InstallRequired ->
            LauncherBanner.installRequired(entry.name)
        entry.status == AgentStatus.NeedsRuntime ->
            LauncherBanner.runtimeRequired(entry.unavailableReason ?: "${entry.name} needs a runtime.")
        else -> LauncherBanner.unavailable(entry.unavailableReason)
    }
}
