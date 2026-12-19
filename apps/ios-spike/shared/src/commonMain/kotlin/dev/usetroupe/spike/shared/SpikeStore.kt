package dev.usetroupe.spike.shared

import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsWatchFrame
import dev.usetroupe.android.feature.chat.transcript.markdown.MarkdownStreamParser
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * The state both iOS variants draw. Variant A reads these flows from Swift through SKIE; variant B
 * collects them in Compose. Nothing here knows which UI is on top.
 */
class SpikeStore {
    private val host = FakeHost()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private val projectsState = MutableStateFlow(decodeProjects(host.projectsFrame()))
    val projects: StateFlow<List<ProjectRow>> = projectsState.asStateFlow()

    /** Streams the fake chat of [projectId] one frame at a time, as a live reply would arrive. */
    fun transcript(projectId: String): StateFlow<Transcript> {
        val name = projectsState.value.firstOrNull { it.id == projectId }?.name ?: projectId
        val state = MutableStateFlow(Transcript(name, FakeHost.CHAT_TITLE, emptyList(), streaming = true))
        scope.launch {
            val fold = TranscriptFold()
            for (frame in host.transcriptFrames(projectId)) {
                val event = (WsCodec.decodeServerFrame(frame) as WsEvent).decode()
                if (fold.apply(event)) {
                    state.value = state.value.copy(messages = fold.messages(streaming = true))
                    delay(FRAME_GAP_MS)
                }
            }
            state.value = state.value.copy(messages = fold.messages(streaming = false), streaming = false)
        }
        return state.asStateFlow()
    }

    fun close() = scope.cancel()

    private fun decodeProjects(frame: String): List<ProjectRow> {
        val update = (WsCodec.decodeServerFrame(frame) as WsWatchFrame).decode()
        val list = (update as WatchUpdate.Projects).list
        return list.projects.filterNot { it.isArchived }.map {
            ProjectRow(
                id = it.id.value,
                name = it.name,
                path = it.path.orEmpty(),
                color = it.color,
                chats = 1 + it.name.length % 7,
                isDefault = it.isDefault,
            )
        }
    }

    private companion object {
        const val FRAME_GAP_MS = 12L
    }
}

/** Folds prompt and chunk events into bubbles; one stream parser per reply, as the Android transcript does. */
private class TranscriptFold {
    private class Reply(val id: String) {
        val text = StringBuilder()
        val parser = MarkdownStreamParser()
    }

    private sealed interface Entry {
        class Prompt(val id: String, val text: String) : Entry

        class Agent(val reply: Reply) : Entry
    }

    private val entries = ArrayList<Entry>()
    private val replies = HashMap<String, Reply>()

    fun apply(event: SessionEvent): Boolean = when (event) {
        is SessionEvent.UserPrompt -> {
            val text = event.content.filterIsInstance<ContentBlock.Text>().joinToString("") { it.text }
            entries += Entry.Prompt("turn:${event.turnId?.value}", text)
            true
        }
        is SessionEvent.MessageChunk -> {
            val id = event.messageId ?: "reply"
            val reply = replies.getOrPut(id) { Reply(id).also { entries += Entry.Agent(it) } }
            (event.content as? ContentBlock.Text)?.let { reply.text.append(it.text) }
            true
        }
        else -> false
    }

    fun messages(streaming: Boolean): List<TranscriptMessage> = entries.mapIndexed { index, entry ->
        when (entry) {
            is Entry.Prompt -> TranscriptMessage(entry.id, Speaker.User, entry.text, emptyList())
            is Entry.Agent -> {
                val text = entry.reply.text.toString()
                val open = streaming && index == entries.lastIndex
                TranscriptMessage(entry.reply.id, Speaker.Agent, text, entry.reply.parser.update(text, open))
            }
        }
    }
}
