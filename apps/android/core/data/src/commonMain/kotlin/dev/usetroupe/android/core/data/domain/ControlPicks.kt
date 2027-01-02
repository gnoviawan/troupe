package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionId
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive

/** A model, a mode, or the value of an option, for one chat. */
sealed interface ControlPick {
    data class Model(val id: String) : ControlPick

    data class Mode(val id: String) : ControlPick

    data class Option(val id: String, val value: JsonPrimitive) : ControlPick
}

/** The order the agent gets them in: another model can change which options there are. */
private val ControlPick.rank: Int
    get() = when (this) {
        is ControlPick.Model -> 0
        is ControlPick.Mode -> 1
        is ControlPick.Option -> 2
    }

private fun ControlPick.replaces(other: ControlPick): Boolean =
    rank == other.rank && (this as? ControlPick.Option)?.id == (other as? ControlPick.Option)?.id

/** A pick the agent does not have yet. */
internal data class PendingPick(
    val pick: ControlPick,
    /** The reader picked it. Else the chat showed it when its agent stopped. */
    val own: Boolean,
    /** The agent did not say what it runs on, so this is set in any case. */
    val unreported: Boolean = false,
    /** A mode that asks less than the one the reader saw when they sent. They have to hear of it first. */
    val unseen: Boolean = false,
    /** It was set for another model, or goes along with this one. A model that does not have it stays on its own value. */
    val optional: Boolean = false,
    /** It was set on the model that runs, before another one was picked. So it stays when the agent refuses that one. */
    val setBefore: Boolean = false,
) {
    /** The reader set this on the model it is for, or on the chat. */
    val chosen: Boolean get() = own && !optional

    /** A message waits for it. A setting that only came with the model does not hold one back. */
    val holds: Boolean get() = chosen || pick !is ControlPick.Option
}

/** What the agent [reported] for one chat, and the picks that are still on their way to it. */
internal data class ChatControls(
    val reported: SessionControls = SessionControls(),
    val pending: List<PendingPick> = emptyList(),
    /** Where in the chat's log [reported] was last changed. */
    val seq: Long? = null,
    /** What each model can be set to, by its id, as far as the phone knows without the chat. */
    val offered: Map<String, List<SessionConfigOption>> = emptyMap(),
    /** The model the chat rests on and what the phone knows it can be set to, for a history that does not say. The agent's own word ends it. */
    val resting: Pair<String, List<SessionConfigOption>>? = null,
) {
    /** [reported], with [resting] where it says nothing. */
    val known: SessionControls
        get() {
            val (model, options) = resting ?: return reported
            if (model != reported.currentModelId || reported.modelSettings.isNotEmpty()) return reported
            return reported.copy(configOptions = reported.configOptions.filter { had -> options.none { it.id == had.id } } + options, settingsUnknown = false)
        }

    /** What the next message runs on. */
    val shown: SessionControls
        get() = pending.fold(known) { controls, next -> controls.with(next.pick).let { if (next.pick is ControlPick.Model) it.settingsFrom(next.pick) else it } }

    /** Another model than [reported] is on has settings of its own. */
    private fun SessionControls.settingsFrom(model: ControlPick.Model): SessionControls {
        if (modelOption == null && !reported.settingsUnknown || currentModelId != model.id || reported.currentModelId == model.id) return this
        val known = offered[model.id]
        return copy(configOptions = listOfNotNull(modelOption, modeOption) + known.orEmpty(), settingsUnknown = known == null)
    }

    /**
     * The reader wants [next]. When that is another model, what they had set on the one before goes along as far
     * as the new one has it, and what was only shown there does not.
     */
    fun wanting(next: PendingPick): ChatControls {
        val model = (next.pick as? ControlPick.Model)?.id
        val before = pending.firstNotNullOfOrNull { (it.pick as? ControlPick.Model)?.id } ?: reported.currentModelId
        if (model == null || model == before) return with(next)
        val runs = before == reported.currentModelId
        return copy(
            pending = pending.mapNotNull {
                if (it.pick !is ControlPick.Option) it else if (it.own) it.copy(optional = true, setBefore = it.setBefore || runs) else null
            },
        ).with(next)
    }

    /**
     * What [shown] says the model that was picked is set to. An agent can stay on the values of the model before,
     * so it has to be told these as well. Not those the reader set, unless this model does not have what they set.
     */
    fun settingsOfPick(): List<PendingPick> {
        val model = pending.firstOrNull { it.own && it.pick is ControlPick.Model && !reported.runs(it.pick) } ?: return emptyList()
        val known = SessionControls(configOptions = offered[(model.pick as ControlPick.Model).id].orEmpty())
        val stands = pending.filter { it.own && (!it.optional || known.offers(it.pick)) }
        return known.picks()
            .filterNot { setting -> stands.any { it.pick.replaces(setting) } }
            .map { PendingPick(it, own = false, unreported = model.unreported) }
    }

    /** With [next] in place of what it replaces. */
    fun with(next: PendingPick): ChatControls =
        copy(pending = (pending.filterNot { next.pick.replaces(it.pick) } + next).sortedBy { it.pick.rank })
}

/** The value these have where [pick] would put its own. */
internal fun SessionControls.valueFor(pick: ControlPick): Any? = when (pick) {
    is ControlPick.Model -> currentModelId
    is ControlPick.Mode -> currentModeId
    is ControlPick.Option -> configOptions.firstOrNull { it.id == pick.id }?.currentValue
}

internal fun SessionControls.runs(pick: ControlPick): Boolean = valueFor(pick) == when (pick) {
    is ControlPick.Model -> pick.id
    is ControlPick.Mode -> pick.id
    is ControlPick.Option -> pick.value
}

/** Whether the agent takes [pick], as far as it said what it offers. */
internal fun SessionControls.offers(pick: ControlPick): Boolean = when (pick) {
    is ControlPick.Model -> modelChoices.isEmpty() || modelChoices.any { it.first == pick.id }
    is ControlPick.Mode -> modeState?.availableModes.orEmpty().let { offered -> offered.isEmpty() || offered.any { it.id == pick.id } }
    is ControlPick.Option -> configOptions.isEmpty() || configOptions.firstOrNull { it.id == pick.id }
        ?.let { option -> option.flatOptions.isEmpty() || option.flatOptions.any { it.value == pick.value.content } } == true
}

/** These controls after [pick], or as they are when the agent does not offer it. */
internal fun SessionControls.with(pick: ControlPick): SessionControls = when {
    !offers(pick) -> this
    pick is ControlPick.Model -> copy(
        models = models?.copy(currentModelId = pick.id),
        configOptions = configOptions.map { if (it == modelOption) it.copy(currentValue = JsonPrimitive(pick.id)) else it },
    )
    pick is ControlPick.Mode -> when (val option = modeOption) {
        null -> copy(modes = modes?.copy(currentModeId = pick.id))
        else -> copy(configOptions = configOptions.map { if (it.id == option.id) it.copy(currentValue = JsonPrimitive(pick.id)) else it })
    }
    pick is ControlPick.Option -> copy(configOptions = configOptions.map { if (it.id == pick.id) it.copy(currentValue = pick.value) else it })
    else -> this
}

/**
 * What a chat with these controls ran on. Without the options that say when the agent asks: the
 * computer puts those back itself, and only where they ask more
 * (`src-tauri/src/acp/manager/option_restore.rs`).
 */
internal fun SessionControls.picks(): List<ControlPick> = buildList {
    currentModelId?.takeIf { it.isNotEmpty() }?.let { add(ControlPick.Model(it)) }
    currentModeId?.takeIf { it.isNotEmpty() }?.let { add(ControlPick.Mode(it)) }
    for (option in configOptions) {
        if (option.category?.value == "model" || option.isMode || option.id == "mode" || decidesApproval(option.id)) continue
        val value = option.currentValue as? JsonPrimitive ?: continue
        if (value !is JsonNull) add(ControlPick.Option(option.id, value))
    }
}

/** `is_approval_option` in `src-tauri/src/acp/approval_reach.rs`. */
internal fun decidesApproval(optionId: String): Boolean =
    optionId.filterNot { it in "-_ " }.lowercase().let { id -> listOf("permission", "approv", "sandbox").any { it in id } }

/** What the reader has to hear about [pick] before anything is sent: mostly that the agent did not take it. */
internal class PickProblem(
    val pick: ControlPick,
    private val what: String,
    private val cause: String?,
    val holds: Boolean = true,
    /** No answer came: nobody refused it. */
    val unanswered: Boolean = false,
) {
    val text: String get() = "$what. ${cause.orEmpty()}".trim()

    /** [text] for the reader whose new chat was not started because of it. */
    val nothingSent: String get() = "$what, so nothing was sent. ${cause.orEmpty()}".trim()
}

private fun ControlPick.words(own: Boolean): String {
    val what = when (this) {
        is ControlPick.Model -> "the model"
        is ControlPick.Mode -> "the mode"
        is ControlPick.Option -> "the setting"
    }
    return if (own) "$what you picked" else "$what shown"
}

internal fun notOffered(name: String, pick: ControlPick, own: Boolean) = PickProblem(pick, "$name does not offer ${pick.words(own)} any more", null)

/** Mostly by another device: the chat is in a mode that asks less, and this phone did not show it. */
internal const val MODE_CHANGED = "This chat's mode has changed"
internal const val LOOK_AT_THE_MODE = "Check it, then try again."

/** Gives an agent the picks of a chat that it does not have yet. */
internal class PickSettler(private val picker: PickerRepository, private val agents: AgentsRepository) {
    /**
     * Sets every pending pick of [chat] on [agent], also those that come while this runs, and answers
     * the ones the agent did not take. What it runs on already, and what it does not offer any more, is
     * not sent. An agent that does not answer one gets none of the others: each could take a minute.
     * When the agent turns out to be gone and [keepIfGone] is set, the picks wait for the next one.
     */
    suspend fun settle(chat: SessionId, agent: AgentId, name: String, configId: String?, keepIfGone: Boolean = false): List<PickProblem> {
        val problems = mutableListOf<PickProblem>()
        while (true) {
            val next = picker.pending(chat).firstOrNull() ?: return problems
            val pick = next.pick
            val now = picker.reported(chat)
            val before = problems.size
            when {
                now.runs(pick) && !next.unreported -> Unit
                now.offers(pick) -> {
                    if (next.own && pick is ControlPick.Model) picker.addSettingsOfPick(chat)
                    val set = picker.set(chat, agent, pick)
                    if (set is ControlResult.Failed && set.code == ControlResult.NO_REPLY) {
                        val waiting = picker.pending(chat)
                        waiting.filter { it === next || it.own }.mapTo(problems) { PickProblem(it.pick, "$name did not switch to ${it.words}", set.message, it.holds, unanswered = true) }
                        waiting.forEach { picker.settled(chat, it) }
                        return problems
                    }
                    if (set is ControlResult.Failed && keepIfGone && agents.refresh()?.none { it.id == agent } == true) return problems
                    // An agent can take a mode and stay in its own.
                    val stayed = pick is ControlPick.Mode && picker.reported(chat).let { it.currentModeId != null && !it.runs(pick) }
                    if (set is ControlResult.Failed || stayed) {
                        val failed = set as? ControlResult.Failed
                        problems += PickProblem(pick, "$name did not switch to ${next.words}", failed?.message, next.holds, unanswered = failed != null && failed.code == null)
                    }
                }
                next.chosen || (pick is ControlPick.Mode && goesPast(configId, now.currentModeId.orEmpty(), pick.id)) ->
                    problems += notOffered(name, pick, next.own)
                // Its options belong to it.
                pick is ControlPick.Model -> picker.dropShownOptions(chat)
            }
            if (next.own && pick is ControlPick.Model && problems.size > before) picker.dropSettingsOf(chat, next)
            if (next.unseen && problems.size == before) problems += PickProblem(pick, MODE_CHANGED, LOOK_AT_THE_MODE)
            picker.settled(chat, next)
        }
    }

    private val PendingPick.words: String get() = pick.words(chosen)
}
