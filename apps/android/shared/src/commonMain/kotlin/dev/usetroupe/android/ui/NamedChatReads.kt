package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.QueuedPrompt
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.session.HostWorkspace
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** The messages between Send and the end of the read of the chats they name. */
internal class NamedChatReads(private val scope: CoroutineScope, private val compute: CoroutineDispatcher) {
    private val _rows = MutableStateFlow<Map<String, List<QueuedPrompt>>>(emptyMap())

    /** By chat: the messages for a chat that works. Its queue shows them behind its own, from the tap on. */
    val rows: StateFlow<Map<String, List<QueuedPrompt>>> = _rows.asStateFlow()

    /** The read behind each of [rows], by its id. */
    private val jobs = HashMap<String, Job>()

    /** The newest read of each chat: messages of one chat that name others keep their order. */
    private val newest = HashMap<String, Job>()

    /** Calls [then] with what was said in the chats [prompt] names; [queued] shows it in [rows] until then. */
    fun start(ws: HostWorkspace, chat: SessionId, turnId: TurnId, prompt: OutgoingPrompt, queued: Boolean, then: (OutgoingPrompt) -> Unit) {
        val ahead = newest[chat.value]
        // Started once its row is there: a read can end at once.
        val job = scope.launch(start = CoroutineStart.LAZY) {
            val whole = ws.withMentionedChats(prompt, compute)
            ahead?.join()
            drop(chat, turnId.value)
            then(whole)
        }
        newest[chat.value] = job
        if (queued) {
            jobs[turnId.value] = job
            _rows.update { it + (chat.value to it[chat.value].orEmpty() + QueuedPrompt(turnId.value, prompt.text, createdAt = 0, blocks = prompt.blocks)) }
        }
        job.start()
    }

    /** The user took [id] back: it does not go out. */
    fun cancel(chat: SessionId, id: String) = drop(chat, id)?.cancel()

    /** The job of [id], whose row goes. */
    private fun drop(chat: SessionId, id: String): Job? {
        _rows.update { all ->
            val left = all[chat.value].orEmpty().filterNot { it.id == id }
            if (left.isEmpty()) all - chat.value else all + (chat.value to left)
        }
        return jobs.remove(id)
    }
}
