package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.AgentStatus
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.QuestionCard
import dev.usetroupe.android.core.data.domain.RunState
import dev.usetroupe.android.core.data.domain.SessionControls
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.design.AgentBrand
import dev.usetroupe.android.core.design.AgentLogoOverride
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.parseAgentBrand
import dev.usetroupe.android.core.model.AgentBrandColor
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.feature.chat.composer.AgentChoice
import dev.usetroupe.android.feature.chat.composer.AgentGroup
import dev.usetroupe.android.feature.chat.composer.AgentOption
import dev.usetroupe.android.feature.chat.composer.AgentQuestion
import dev.usetroupe.android.feature.chat.composer.ChangesRequest
import dev.usetroupe.android.feature.chat.composer.ViewOnlyCard
import dev.usetroupe.android.feature.hosts.ChangesRequestStatus
import dev.usetroupe.android.feature.hosts.DeviceChangesBannerUi
import dev.usetroupe.android.feature.hosts.HostsLogic
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.DecisionTool
import dev.usetroupe.android.feature.chat.composer.LauncherBanner
import dev.usetroupe.android.feature.chat.composer.ModelChoice
import dev.usetroupe.android.feature.chat.composer.ModelListState
import dev.usetroupe.android.feature.chat.composer.ModelPickerState
import dev.usetroupe.android.feature.chat.composer.OptionChoice
import dev.usetroupe.android.feature.chat.composer.PermissionChoice
import dev.usetroupe.android.feature.chat.composer.PermissionKind
import dev.usetroupe.android.feature.chat.composer.PermissionRequest
import dev.usetroupe.android.feature.chat.composer.QuestionOption as UiQuestionOption
import dev.usetroupe.android.feature.chat.composer.QuestionStep
import dev.usetroupe.android.feature.chat.composer.QueuedPrompt as UiQueuedPrompt
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.EmptyHero
import dev.usetroupe.android.feature.chat.transcript.OlderHistory
import dev.usetroupe.android.feature.chat.transcript.OlderHistoryPhase
import kotlinx.serialization.json.JsonArray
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

    fun transcript(
        model: TranscriptModel?,
        opening: Opening,
        olderPhase: OlderHistoryPhase,
        projectName: String?,
        quick: Boolean,
        projection: WorkProjection? = null,
    ): ChatTranscriptUiState {
        val hero = EmptyHero(projectName = projectName, quick = quick)
        val phase = when {
            opening is Opening.Failed -> ChatPhase.RestoreFailed(opening.message)
            model == null || opening == Opening.Loading -> ChatPhase.Restoring
            model.gone -> ChatPhase.SessionGone
            else -> ChatPhase.Ready
        }
        if (model == null) return ChatTranscriptUiState(phase = phase, hero = hero)
        return ChatTranscriptUiState(
            phase = phase,
            rows = WorkMapping.rows(model, projection ?: WorkMapping.project(model)),
            runningIndicator = model.busy,
            olderHistory = OlderHistory(phase = olderPhase, atHead = !model.hasOlder),
            hero = hero,
            notesEnabled = false,
            filePathLinks = false,
        )
    }

    fun permissionKind(kind: PermissionOptionKind): PermissionKind = when (kind.value) {
        "allow_once" -> PermissionKind.AllowOnce
        "allow_always" -> PermissionKind.AllowAlways
        "reject_once" -> PermissionKind.RejectOnce
        "reject_always" -> PermissionKind.RejectAlways
        else -> PermissionKind.Other
    }

    /** The decision card for [card]; [agentName] is who is paused (`PermissionRequested`, `SessionEvents.kt`). */
    fun permission(card: PermissionCard, agentName: String = "The agent"): PermissionRequest = PermissionRequest(
        requestId = card.requestId,
        toolTitle = card.title.ifBlank { card.toolCallId ?: "this action" },
        options = card.options.map { PermissionChoice(it.optionId, it.name, permissionKind(it.kind)) },
        tool = decisionTool(card.kind),
        agentName = agentName,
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
     * stepper). The panel reads a "(Recommended)" label suffix itself.
     */
    fun question(card: QuestionCard): AgentQuestion = AgentQuestion(
        requestId = card.questionId,
        steps = listOf(
            QuestionStep(
                heading = card.question,
                options = card.options.map { UiQuestionOption(it.value, it.label, it.description) },
                multiSelect = card.multiSelect,
                allowFreeText = card.allowFreeText,
            ),
        ),
    )

    /** The failed-turn band: the turn's own error, else a refused send. */
    fun notice(model: TranscriptModel?, prompt: PromptState): ComposerNotice? {
        val turnError = model?.lastError?.takeIf { model.runState == RunState.Failed }
        if (turnError != null) {
            return ComposerNotice.TurnError(message = turnError.message, code = turnError.code?.toString(), data = turnError.providerCode)
        }
        val sendError = prompt.lastError ?: return null
        return ComposerNotice.TurnError(message = sendError.message, code = sendError.code)
    }

    fun queue(prompt: PromptState): List<UiQueuedPrompt> =
        prompt.queued.map { UiQueuedPrompt(id = it.id, summary = it.preview) }

    /** `selector-model.ts` `AGENT_GROUPS`: ready, needs setup, install. */
    fun group(entry: ComposerAgentEntry): AgentGroup = when (entry.status) {
        AgentStatus.Ready -> if (entry.ready) AgentGroup.Ready else AgentGroup.Setup
        AgentStatus.InstallRequired -> AgentGroup.Install
        AgentStatus.NeedsRuntime, AgentStatus.ManualInstall, AgentStatus.Unavailable -> AgentGroup.Setup
    }

    fun agents(entries: List<ComposerAgentEntry>): List<AgentChoice> =
        entries.map { AgentChoice(id = it.configId, name = it.name, group = group(it), logo = logo(it)) }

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
     * The chat's picker: the live controls (models, mode, effort) of [controls] on the agent the
     * chat runs. Navigation fields stay at their defaults; the ViewModel keeps its own.
     */
    fun picker(
        agentKey: String,
        agentName: String,
        controls: SessionControls,
        entries: List<ComposerAgentEntry>,
        enabled: Boolean,
        emptyChat: Boolean,
    ): ModelPickerState {
        val choices = controls.modelChoices
        val current = controls.currentModelId
        val models = if (choices.isEmpty()) {
            ModelListState.NoChoice
        } else {
            ModelListState.Loaded(choices.map { (id, name) -> ModelChoice(id, name) }, current)
        }
        val label = choices.firstOrNull { it.first == current }?.second ?: agentName
        val options = buildList {
            controls.modes?.let { modes ->
                add(
                    AgentOption.Choice(
                        id = MODE_OPTION_ID,
                        label = "Mode",
                        value = modes.currentModeId,
                        choices = modes.availableModes.map { OptionChoice(it.id, it.name, it.description) },
                        isMode = true,
                    ),
                )
            }
            controls.thoughtLevelOption?.let { option ->
                add(
                    AgentOption.Choice(
                        id = option.id,
                        label = option.name,
                        value = (option.currentValue as? kotlinx.serialization.json.JsonPrimitive)?.content.orEmpty(),
                        choices = option.flatOptions.map { OptionChoice(it.value, it.name, it.description) },
                    ),
                )
            }
        }
        val effort = controls.thoughtLevelOption?.let { option ->
            val value = (option.currentValue as? kotlinx.serialization.json.JsonPrimitive)?.content
            option.flatOptions.firstOrNull { it.value == value }?.name
        }
        return ModelPickerState(
            agentId = agentKey,
            agentName = agentName,
            label = label,
            effortLabel = effort,
            modeId = controls.currentModeId,
            enabled = enabled,
            agents = agents(entries),
            models = models,
            options = options,
            emptyChat = emptyChat,
        )
    }

    /**
     * The launcher banner for an agent that cannot start yet (`launcher/banners.tsx`). This client
     * installs neither agents nor runtimes, so those banners say where to do it instead of offering
     * an Install button.
     */
    fun banner(entry: ComposerAgentEntry?): LauncherBanner? = when {
        entry == null -> null
        entry.ready -> null
        entry.status == AgentStatus.InstallRequired ->
            LauncherBanner.installRequired(entry.name).copy(body = "Install ${entry.name} in Troupe on your computer, then start the chat here.", actions = emptyList())
        entry.status == AgentStatus.NeedsRuntime ->
            LauncherBanner.runtimeRequired(entry.unavailableReason ?: "${entry.name} needs a runtime.", uv = entry.runtimeLauncher == "uvx")
                .copy(actions = emptyList())
        else -> LauncherBanner.unavailable(entry.unavailableReason)
    }
}
