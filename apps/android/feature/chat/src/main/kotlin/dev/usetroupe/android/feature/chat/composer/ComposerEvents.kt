package dev.usetroupe.android.feature.chat.composer

/**
 * Events from the model picker. Navigation, search and optimistic picks are local ([reduce]);
 * the wiring also acts on [SelectModel], [PickAgent], [SetOption], [ToggleOption],
 * [ToggleFavorite] and [ListAction].
 */
sealed interface ModelPickerEvent {
    data object Open : ModelPickerEvent
    data object Close : ModelPickerEvent
    data object Back : ModelPickerEvent
    data object OpenProviders : ModelPickerEvent
    data class OpenOption(val optionId: String) : ModelPickerEvent
    data class QueryChanged(val query: String) : ModelPickerEvent
    data class ProviderQueryChanged(val query: String) : ModelPickerEvent
    data class PickAgent(val agentId: String) : ModelPickerEvent
    data class SelectModel(val modelId: String) : ModelPickerEvent
    data class SetOption(val optionId: String, val value: String) : ModelPickerEvent
    data class ToggleOption(val optionId: String, val checked: Boolean) : ModelPickerEvent
    data class ToggleFavorite(val modelId: String, val favorite: Boolean) : ModelPickerEvent

    /** A button on the failed-list card (`Try again`, `Use {agent}`, `Sign in to {agent}`). */
    data class ListAction(val label: String) : ModelPickerEvent
}

/** Events from an agent question. Picks and paging are local; [Submit], [Cancel] go to the host. */
sealed interface QuestionEvent {
    data class Pick(val value: String) : QuestionEvent
    data class OtherTextChanged(val text: String) : QuestionEvent
    data class Page(val index: Int) : QuestionEvent
    data class Minimize(val minimized: Boolean) : QuestionEvent
    data object Skip : QuestionEvent
    data object Next : QuestionEvent
    data object Submit : QuestionEvent
    data object Cancel : QuestionEvent
}

sealed interface ComposerEvent {
    data class DraftChanged(val draft: ComposerDraft) : ComposerEvent
    data object Send : ComposerEvent
    data object Stop : ComposerEvent

    data object OpenAddSheet : ComposerEvent
    data object CloseSheet : ComposerEvent

    /** `@` or `/` from the Add sheet, inserted at the caret as plain text. */
    data class InsertTrigger(val trigger: String) : ComposerEvent

    data object ToggleQueue : ComposerEvent
    data class SendQueuedNow(val id: String) : ComposerEvent

    /** Moves the prompt's text back into the draft; the host drops it from the queue. */
    data class EditQueued(val id: String) : ComposerEvent
    data class RemoveQueued(val id: String) : ComposerEvent
    data class MoveQueued(val from: Int, val to: Int) : ComposerEvent
    data object ClearQueue : ComposerEvent

    /** [optionId] null is `Cancel request` (the agent offered no reject option). */
    data class RespondPermission(val requestId: String, val optionId: String?) : ComposerEvent

    data object RetryTurn : ComposerEvent
    data object DismissError : ComposerEvent
    data object ToggleErrorDetails : ComposerEvent
    data object ResumeChat : ComposerEvent
    data object NewChat : ComposerEvent

    data class Picker(val event: ModelPickerEvent) : ComposerEvent
    data class Question(val event: QuestionEvent) : ComposerEvent
}

/** Applies the local part of [event]; host intents return the state unchanged. */
fun ComposerUiState.reduce(event: ComposerEvent): ComposerUiState = when (event) {
    is ComposerEvent.DraftChanged -> copy(draft = event.draft)
    ComposerEvent.OpenAddSheet -> copy(sheet = ComposerSheet.Add)
    ComposerEvent.CloseSheet -> copy(sheet = null)
    is ComposerEvent.InsertTrigger -> copy(sheet = null, draft = draft.insert(event.trigger))
    ComposerEvent.ToggleQueue -> copy(queueExpanded = !queueExpanded)
    ComposerEvent.ToggleErrorDetails -> when (val n = notice) {
        is ComposerNotice.TurnError -> copy(notice = n.copy(detailsOpen = !n.detailsOpen))
        else -> this
    }
    ComposerEvent.DismissError -> if (notice is ComposerNotice.TurnError) copy(notice = null) else this
    is ComposerEvent.EditQueued -> {
        val item = queue.firstOrNull { it.id == event.id }
        if (item == null || !item.textOnly) this else copy(draft = draft.appendBlock(item.summary))
    }
    is ComposerEvent.Picker -> copy(picker = picker.reduce(event.event))
    is ComposerEvent.Question -> copy(question = question?.reduce(event.event))
    else -> this
}

fun ModelPickerState.reduce(event: ModelPickerEvent): ModelPickerState = when (event) {
    ModelPickerEvent.Open -> if (enabled) copy(sheetOpen = true, path = emptyList(), query = "", providerQuery = "") else this
    ModelPickerEvent.Close -> copy(sheetOpen = false, path = emptyList())
    ModelPickerEvent.Back -> copy(path = path.dropLast(1))
    ModelPickerEvent.OpenProviders -> copy(path = path + ModelSheetRoute.Providers, providerQuery = "")
    is ModelPickerEvent.OpenOption -> copy(path = path + ModelSheetRoute.Option(event.optionId))
    is ModelPickerEvent.QueryChanged -> copy(query = event.query)
    is ModelPickerEvent.ProviderQueryChanged -> copy(providerQuery = event.query)
    is ModelPickerEvent.PickAgent -> {
        val agent = agents.firstOrNull { it.id == event.agentId }
        if (agent?.group == AgentGroup.Ready) copy(viewingAgentId = agent.id, path = emptyList(), query = "") else this
    }
    is ModelPickerEvent.SelectModel -> copy(sheetOpen = false, path = emptyList())
    is ModelPickerEvent.SetOption -> copy(
        options = options.map { if (it is AgentOption.Choice && it.id == event.optionId) it.copy(value = event.value) else it },
        path = path.dropLast(1),
    )
    is ModelPickerEvent.ToggleOption -> copy(
        options = options.map { if (it is AgentOption.Toggle && it.id == event.optionId) it.copy(checked = event.checked) else it },
    )
    is ModelPickerEvent.ToggleFavorite -> when (val list = models) {
        is ModelListState.Loaded -> copy(
            models = list.copy(models = list.models.map { if (it.id == event.modelId) it.copy(favorite = event.favorite) else it }),
        )
        else -> this
    }
    is ModelPickerEvent.ListAction -> this
}

fun AgentQuestion.reduce(event: QuestionEvent): AgentQuestion {
    val step = steps.getOrNull(index) ?: return this
    fun withStep(next: QuestionStep) = copy(steps = steps.toMutableList().also { it[index] = next })
    return when (event) {
        is QuestionEvent.Pick -> withStep(step.pick(event.value))
        is QuestionEvent.OtherTextChanged -> withStep(step.typeOther(event.text))
        is QuestionEvent.Page -> copy(index = event.index.coerceIn(0, steps.lastIndex))
        is QuestionEvent.Minimize -> copy(minimized = event.minimized)
        QuestionEvent.Skip -> {
            val skipped = withStep(step.copy(selected = emptySet(), otherText = "", skipped = true))
            if (index < steps.lastIndex) skipped.copy(index = index + 1) else skipped
        }
        QuestionEvent.Next -> if (index < steps.lastIndex && step.answered) copy(index = index + 1) else this
        QuestionEvent.Submit, QuestionEvent.Cancel -> this
    }
}

/** Single choice replaces the pick and clears typed text; multi choice toggles (`AskUserQuestion.tsx:58-70`). */
fun QuestionStep.pick(value: String): QuestionStep = if (multiSelect) {
    copy(selected = if (value in selected) selected - value else selected + value, skipped = false)
} else {
    copy(selected = setOf(value), otherText = "", skipped = false)
}

/** Typing on a single-choice question clears the pick (`AskUserQuestion.tsx:72-79`). */
fun QuestionStep.typeOther(text: String): QuestionStep =
    if (!multiSelect && text.isNotBlank()) copy(otherText = text, selected = emptySet(), skipped = false) else copy(otherText = text)

/** What a submit sends for one step: the picks plus the trimmed typed answer. */
fun QuestionStep.answers(): List<String> =
    options.map { it.value }.filter { it in selected } + listOfNotNull(otherText.trim().takeIf { it.isNotEmpty() })
