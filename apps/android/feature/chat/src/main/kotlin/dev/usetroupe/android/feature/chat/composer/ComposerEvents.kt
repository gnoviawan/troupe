package dev.usetroupe.android.feature.chat.composer

/**
 * Events from the model picker. Navigation, search and optimistic picks are local ([reduce]);
 * the wiring also acts on [SelectModel], [PickAgent], [SetOption], [ToggleOption] and
 * [ListAction].
 */
sealed interface ModelPickerEvent {
    data object Open : ModelPickerEvent
    data object Close : ModelPickerEvent
    data object Back : ModelPickerEvent

    data object OpenMoreAgents : ModelPickerEvent

    /** The page of the picked model, from its row and from the level in the chip. */
    data object OpenModel : ModelPickerEvent

    /** The Agents page, where one is installed or signed in. */
    data object OpenAgents : ModelPickerEvent

    /** The page with the accounts and what is left of each. */
    data object OpenAccounts : ModelPickerEvent
    data class OpenOption(val optionId: String) : ModelPickerEvent

    /** The mode chip: the mode sheet. */
    data object OpenMode : ModelPickerEvent
    data class QueryChanged(val query: String) : ModelPickerEvent

    /** Another agent's row. A new chat starts on it; a running chat hands over on the next message. */
    data class PickAgent(val agentId: String) : ModelPickerEvent
    data class SelectModel(val modelId: String) : ModelPickerEvent

    /** The agent, the model and the effort of [pick], all at once. */
    data class PickRecent(val pick: RecentPick) : ModelPickerEvent
    data class SetOption(val optionId: String, val value: String) : ModelPickerEvent
    data class ToggleOption(val optionId: String, val checked: Boolean) : ModelPickerEvent

    /** Try again on [ModelSettings.Unknown]: the agent is asked what the picked model can be set to. */
    data object AskSettings : ModelPickerEvent

    /** A risky mode was tapped: the sheet asks first, and only its confirm sends [SetOption]. */
    data class RequestBypass(val optionId: String, val value: String) : ModelPickerEvent

    /** A button on the failed-list card (`Try again`, `Use {agent}`, `Sign in to {agent}`). */
    data class ListAction(val label: String) : ModelPickerEvent
}

/**
 * Events from an agent question. Picks and paging are local; [Submit] and [Cancel] go to the host.
 * The card sends [Cancel] for "Skip question" when nothing would be answered (see [skipEvent]).
 */
sealed interface QuestionEvent {
    data class Pick(val value: String) : QuestionEvent
    data class OtherTextChanged(val text: String) : QuestionEvent
    data class Page(val index: Int) : QuestionEvent
    data object Skip : QuestionEvent
    data object Next : QuestionEvent
    data object Submit : QuestionEvent
    data object Cancel : QuestionEvent
}

sealed interface ComposerEvent {
    data class DraftChanged(val draft: ComposerDraft) : ComposerEvent

    /** Dictated [words] whose composer left before they were used: they are for the draft of [stay] ([ComposerUiState.stay]). */
    data class Spoken(val words: String, val stay: Any?) : ComposerEvent
    data object Send : ComposerEvent
    data object Stop : ComposerEvent

    /** Sends the draft into the running turn, which goes on. Offered only with [ComposerUiState.canSteer]. */
    data object Steer : ComposerEvent

    /** Sends what is typed, so under a request it answers that one. */
    val sendsDraft: Boolean get() = this == Send || this == Steer

    /** Asks the agent to shorten its context. Offered only with [ContextMeter.canCompact]. */
    data object Compact : ComposerEvent

    data object OpenAddSheet : ComposerEvent
    data object CloseSheet : ComposerEvent

    /** The `+` sheet, the `@` and `/` menus and the attachment chips. */
    data class Assist(val event: AssistEvent) : ComposerEvent

    /** "Send now": steer this queued prompt into the turn, or stop the turn and send it when the agent cannot be steered. */
    data class SendQueuedNow(val id: String) : ComposerEvent

    /** Moves the prompt's text back into the draft; the host drops it from the queue. */
    data class EditQueued(val id: String) : ComposerEvent
    data class RemoveQueued(val id: String) : ComposerEvent

    /** [to] is the place in the queue, which the messages that are still held or read are not in. */
    data class MoveQueued(val id: String, val to: Int) : ComposerEvent

    /** Sends the messages that wait since the app was closed. */
    data object SendHeld : ComposerEvent

    /** All the messages that wait, in a sheet. */
    data object ShowQueue : ComposerEvent

    /** [optionId] null rejects by cancelling the request (the agent offered no reject option). */
    data class RespondPermission(val requestId: String, val optionId: String?) : ComposerEvent

    /** "Always allow" opens a confirm naming [scope] before it answers. */
    data class AskAlways(val requestId: String, val optionId: String, val label: String, val scope: String) : ComposerEvent

    /** "Show all": the whole command of this request, or its plan, in a sheet. */
    data class ShowCommand(val requestId: String) : ComposerEvent

    /** "Review" on an install request: all of it in a sheet. */
    data class ShowInstall(val requestId: String) : ComposerEvent
    data class Install(val event: InstallEvent) : ComposerEvent

    /** Put away how the install [requestId] ended. */
    data class CloseOutcome(val requestId: String) : ComposerEvent

    /** View-only: ask the computer's owner to let this phone make changes (`devices.request_changes`). */
    data object AskToMakeChanges : ComposerEvent

    data object RetryTurn : ComposerEvent
    data object DismissError : ComposerEvent
    data object ToggleErrorDetails : ComposerEvent
    data object ResumeChat : ComposerEvent

    /** The limit's button: goes on with the other account it names. */
    data object GoOn : ComposerEvent
    data object NewChat : ComposerEvent

    data class Picker(val event: ModelPickerEvent) : ComposerEvent
    data class Question(val event: QuestionEvent) : ComposerEvent
    data class Elicitation(val event: ElicitationEvent) : ComposerEvent

    /** Leave Edit and resend: the draft is cleared (v2 G2 "Cancel"). */
    data object CancelEdit : ComposerEvent
}

/** Applies the local part of [event]; host intents return the state unchanged. */
fun ComposerUiState.reduce(event: ComposerEvent): ComposerUiState = when (event) {
    is ComposerEvent.DraftChanged -> copy(draft = event.draft, assist = assist.copy(local = assist.afterEdit(event.draft)))
    ComposerEvent.OpenAddSheet -> copy(sheet = ComposerSheet.Add, assist = assist.copy(local = assist.local.copy(sheetQuery = "")))
    ComposerEvent.CloseSheet -> copy(sheet = null)
    is ComposerEvent.Assist -> {
        val result = assist.reduce(draft, event.event)
        copy(draft = result.draft, assist = assist.copy(local = result.local), sheet = if (event.event.closesSheet) null else sheet)
    }
    is ComposerEvent.AskAlways -> copy(sheet = ComposerSheet.ConfirmAlways(event.requestId, event.optionId, event.label, event.scope))
    is ComposerEvent.ShowCommand -> copy(sheet = ComposerSheet.Command(event.requestId))
    ComposerEvent.ShowQueue -> copy(sheet = ComposerSheet.Queue)
    is ComposerEvent.ShowInstall -> copy(sheet = ComposerSheet.Install(event.requestId))
    is ComposerEvent.Install -> copy(install = install?.reduce(event.event))
    is ComposerEvent.CloseOutcome -> if (installOutcome?.requestId == event.requestId) copy(installOutcome = null) else this
    is ComposerEvent.RespondPermission -> if (sheet is ComposerSheet.ConfirmAlways || sheet is ComposerSheet.Command) copy(sheet = null) else this
    ComposerEvent.ToggleErrorDetails -> when (val n = notice) {
        is ComposerNotice.TurnError -> copy(notice = n.copy(detailsOpen = !n.detailsOpen))
        else -> this
    }
    ComposerEvent.DismissError -> if (notice is ComposerNotice.TurnError) copy(notice = null) else this
    is ComposerEvent.EditQueued -> {
        val item = queue.firstOrNull { it.id == event.id }
        if (item == null || !item.textOnly) {
            this
        } else {
            copy(
                draft = draft.appendBlock(ComposerDraft.fromDisplay(item.editText)),
                assist = assist.copy(local = assist.local.copy(untouched = true)),
                sheet = null,
            )
        }
    }
    is ComposerEvent.Picker -> copy(picker = picker.reduce(event.event))
    is ComposerEvent.Question -> copy(question = question?.reduce(event.event))
    is ComposerEvent.Elicitation -> copy(elicitation = elicitation?.reduce(event.event))
    ComposerEvent.CancelEdit -> copy(draft = ComposerDraft(), editing = false)
    else -> this
}

fun ModelPickerState.reduce(event: ModelPickerEvent): ModelPickerState = when (event) {
    ModelPickerEvent.Open -> if (enabled) copy(sheetOpen = true, path = emptyList(), query = "") else this
    ModelPickerEvent.Close, ModelPickerEvent.OpenAgents, ModelPickerEvent.OpenAccounts -> copy(sheetOpen = false, path = emptyList())
    ModelPickerEvent.Back -> copy(path = path.dropLast(1))
    ModelPickerEvent.OpenMoreAgents -> copy(path = listOf(ModelSheetRoute.MoreAgents), query = "")
    ModelPickerEvent.OpenModel -> if (enabled) copy(sheetOpen = true, path = listOf(ModelSheetRoute.Model), query = if (sheetOpen) query else "") else this
    is ModelPickerEvent.OpenOption -> copy(path = path + ModelSheetRoute.Option(event.optionId))
    ModelPickerEvent.OpenMode -> {
        if (enabled && modeOption != null) copy(sheetOpen = true, path = listOf(ModelSheetRoute.Mode), query = "") else this
    }
    is ModelPickerEvent.QueryChanged -> copy(query = event.query)
    is ModelPickerEvent.PickAgent -> copy(path = emptyList(), query = "")
    // On the sheet its page comes. `/` picks a model too.
    is ModelPickerEvent.SelectModel -> copy(models = models.picking(event.modelId)).let {
        if (!sheetOpen || canSet(event.modelId) == false) it.copy(path = emptyList()) else it.copy(path = listOf(ModelSheetRoute.Model))
    }
    is ModelPickerEvent.SetOption -> copy(
        mode = mode?.let { if (it.id == event.optionId) it.copy(value = event.value) else it },
        settings = settings.changed(event.optionId) { if (it is AgentOption.Choice) it.copy(value = event.value) else it },
        // A mode is one tap. The model sheet closes itself after an effort, and stays for the others.
        sheetOpen = sheetOpen && ModelSheetRoute.Mode !in path,
        path = when {
            ModelSheetRoute.Mode in path -> emptyList()
            path.lastOrNull() is ModelSheetRoute.Option -> path.dropLast(1)
            else -> path
        },
    )
    is ModelPickerEvent.RequestBypass -> copy(path = path + ModelSheetRoute.ConfirmBypass(event.optionId, event.value))
    is ModelPickerEvent.ToggleOption -> copy(
        settings = settings.changed(event.optionId) { if (it is AgentOption.Toggle) it.copy(checked = event.checked) else it },
    )
    is ModelPickerEvent.ListAction, is ModelPickerEvent.PickRecent, ModelPickerEvent.AskSettings -> this
}

private fun ModelListState.picking(modelId: String): ModelListState =
    if (this is ModelListState.Loaded && models.any { it.id == modelId }) copy(currentModelId = modelId) else this

fun AgentQuestion.reduce(event: QuestionEvent): AgentQuestion {
    val step = steps.getOrNull(index) ?: return this
    fun withStep(next: QuestionStep) = copy(steps = steps.toMutableList().also { it[index] = next })
    return when (event) {
        is QuestionEvent.Pick -> withStep(step.pick(event.value))
        is QuestionEvent.OtherTextChanged -> withStep(step.typeOther(event.text))
        is QuestionEvent.Page -> copy(index = event.index.coerceIn(0, steps.lastIndex))
        QuestionEvent.Skip -> {
            val skipped = withStep(step.copy(selected = emptySet(), otherText = "", skipped = true, preselected = false))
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
    copy(selected = setOf(value), otherText = "", skipped = false, preselected = false)
}

/** Typing on a single-choice question clears the pick (`AskUserQuestion.tsx:72-79`). */
fun QuestionStep.typeOther(text: String): QuestionStep =
    if (!multiSelect && text.isNotBlank()) copy(otherText = text, selected = emptySet(), skipped = false, preselected = false) else copy(otherText = text)

/**
 * A single choice comes with a pick, so one tap answers: the option the agent recommends, else the first.
 * Several choices and a question with only a typed answer come with none.
 */
fun QuestionStep.preselect(): QuestionStep {
    if (multiSelect) return this
    val pick = options.firstOrNull { splitRecommended(it.label).second } ?: options.firstOrNull() ?: return this
    return copy(selected = setOf(pick.value), preselected = true)
}

/** While the reader types an answer: a pick the card made lets go, their own stays. */
fun AgentQuestion.inOwnWords(): AgentQuestion {
    val step = steps.getOrNull(index)?.takeIf { it.preselected && it.allowFreeText } ?: return this
    return copy(steps = steps.toMutableList().also { it[index] = step.copy(selected = emptySet(), preselected = false) })
}

/** What a submit sends for one step: the picks plus the trimmed typed answer. */
fun QuestionStep.answers(): List<String> =
    options.map { it.value }.filter { it in selected } + listOfNotNull(otherText.trim().takeIf { it.isNotEmpty() })

/** "Skip question": on the last step with nothing answered it cancels the question, else it skips the step. */
fun AgentQuestion.skipEvent(): QuestionEvent {
    val last = index >= steps.lastIndex
    val anyAnswered = steps.withIndex().any { (i, step) -> i != index && step.answered }
    return if (last && !anyAnswered) QuestionEvent.Cancel else QuestionEvent.Skip
}

/** The answer button: enabled when this step is answered, or on the last step once any step is. */
fun AgentQuestion.canAnswer(): Boolean {
    val step = steps.getOrNull(index) ?: return false
    if (submitting) return false
    return step.answered || (index == steps.lastIndex && steps.any { it.answered })
}
