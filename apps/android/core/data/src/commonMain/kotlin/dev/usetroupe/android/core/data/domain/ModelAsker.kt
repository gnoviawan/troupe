package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.SetConfigOptionPayload
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.RequestFailure
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonPrimitive

/**
 * Asks agents what a model can be set to, before a chat runs on it. An agent says so only of the model
 * a session is on, so there is one session for the questions, which is put on one model after the
 * other. It is no chat. Every answer goes to [catalogs] under the model it is of, so a late one cannot
 * land on the model picked since.
 */
class ModelAsker internal constructor(
    private val link: HostLink,
    private val actions: ChatActions,
    private val catalogs: AgentCatalogs,
    private val scope: CoroutineScope,
) {
    private class Session(val project: ProjectId, val configId: String, val open: AskedSession.Open) {
        var controls = open.controls
    }

    /** Held by the one who asks, or ends the session. */
    private val turn = Mutex()
    private var session: Session? = null
    private var idle: Job? = null

    /** One question; another one of the same is not the same question. */
    private class Question(val project: ProjectId, val configId: String) {
        fun goesTo(other: Question) = project == other.project && configId == other.configId
    }

    private val newest = MutableStateFlow<Question?>(null)
    private val kept = MutableStateFlow(false)

    /**
     * What [entry]'s agent offers, and what [modelId] can be set to; a null [modelId] is the one the agent
     * starts on. Of several that wait only the last one is asked, and one to another agent ends the one that
     * is being asked: an agent can take long to start. It goes on when the caller leaves.
     */
    suspend fun ask(project: Project, entry: ComposerAgentEntry, modelId: String?): AskResult {
        val mine = Question(project.id, entry.configId)
        newest.value = mine
        return scope.async {
            val heard = mutableListOf<suspend () -> Unit>()
            val result = turn.withLock {
                if (mine !== newest.value) return@withLock AskResult.Overtaken
                idle?.cancel()
                answerUnlessLeft(mine) { answer(project, entry, modelId, heard) }.also {
                    if (kept.value) endWhenIdle() else if (mine === newest.value) end()
                }
            }
            // Not before: the store can take its time, and neither the session nor the next question waits for it.
            heard.forEach { it() }
            result
        }.awaitOrNull() ?: AskResult.Failed(null, ChatActions.NO_ANSWER)
    }

    /** While [open] the session stays after an answer, so that the next model is quick. Else it goes after the last one. */
    fun keepOpen(open: Boolean) {
        kept.value = open
        if (!open) scope.launch { turn.withLock { if (!kept.value) end() } }
    }

    private suspend fun answerUnlessLeft(mine: Question, answer: suspend () -> AskResult): AskResult = coroutineScope {
        val answering = async { answer() }
        val left = launch {
            newest.first { it != null && !it.goesTo(mine) }
            answering.cancel()
        }
        (answering.awaitOrNull() ?: AskResult.Overtaken).also { left.cancel() }
    }

    private suspend fun answer(project: Project, entry: ComposerAgentEntry, modelId: String?, heard: MutableList<suspend () -> Unit>): AskResult {
        val before = session?.takeIf { it.project == project.id && it.configId == entry.configId }
        if (before != null) {
            val answer = before.settingsOf(modelId, entry, heard)
            if (answer is AskResult.Offered) return answer
            // The computer refused: the agent, or its session, ended meanwhile. No answer at all would only take as long again.
            if ((answer as? AskResult.Failed)?.code == null) return answer.also { end() }
        }
        end()
        return when (val opened = openSession(project, entry)) {
            is AskedSession.Failed -> AskResult.Failed(opened.code, opened.message)
            is AskedSession.Open -> {
                val now = Session(project.id, entry.configId, opened)
                session = now
                heard += { catalogs.keep(entry.configId, opened.controls) }
                now.settingsOf(modelId, entry, heard)
            }
        }
    }

    /** The computer may open the session after nobody waits for it any more, and then it has to go again. */
    private suspend fun openSession(project: Project, entry: ComposerAgentEntry): AskedSession {
        val opening = scope.async { actions.openToAsk(project, entry) }
        try {
            return opening.await()
        } catch (e: CancellationException) {
            scope.launch { (opening.await() as? AskedSession.Open)?.let(actions::dropAsked) }
            throw e
        }
    }

    /** `set_config_option` answers with the whole new list, where `set_model` answers nothing and only tells who watches the session (`command_loop.rs`). */
    private suspend fun Session.settingsOf(modelId: String?, entry: ComposerAgentEntry, heard: MutableList<suspend () -> Unit>): AskResult {
        val option = controls.modelOption
        // Without a model option nothing says that the settings go with the model.
        if (modelId == null || option == null || controls.currentModelId == modelId) return AskResult.Offered(controls)
        val reply = link.request(WsMethods.SetConfigOption, SetConfigOptionPayload(open.agent, open.id, option.id, JsonPrimitive(modelId)))
        // It took the model and sent no list ([PickerRepository.set]): the settings are those of the model before.
        if (reply.requestFailureOrNull() == RequestFailure.Malformed) return AskResult.Failed(null, "${entry.name} did not say what this model can be set to.")
        val list = reply.okOrNull() ?: return AskResult.Failed(reply.errOrNull()?.code?.value, reply.failureText())
        controls = controls.copy(configOptions = list).onItsModelOption()
        val now = controls
        now.currentModelId?.let { heard += { catalogs.learn(entry.configId, it, now.modelSettings) } }
        return if (controls.currentModelId == modelId) AskResult.Offered(controls) else AskResult.Failed(null, "${entry.name} did not take this model.")
    }

    private fun endWhenIdle() {
        idle = scope.launch {
            delay(IDLE_MS)
            turn.withLock { end() }
        }
    }

    private fun end() {
        session?.let { actions.dropAsked(it.open) }
        session = null
    }

    companion object {
        /** An open sheet that nobody touches does not keep a session on the computer. */
        const val IDLE_MS: Long = 60_000
    }
}
