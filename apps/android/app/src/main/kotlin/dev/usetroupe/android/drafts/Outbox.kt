package dev.usetroupe.android.drafts

import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.LOOK_BACK_MS
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.Recorded
import dev.usetroupe.android.core.data.domain.SteerStage
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.ui.backBefore
import dev.usetroupe.android.ui.withMentionedChats
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The waiting messages of a chat as they go out, the turn they waited for and the [mode] the chat was seen in. A line each in its record. */
internal data class QueueNote(val behind: String? = null, val mode: String? = null, val ids: List<String> = emptyList()) {
    fun record(): ComposerDraft = if (ids.isEmpty()) ComposerDraft() else ComposerDraft((listOf(behind ?: NONE, mode ?: NONE) + ids).joinToString("\n"))

    companion object {
        private const val NONE = "-"

        fun of(record: ComposerDraft?): QueueNote {
            val lines = record?.text?.lines().orEmpty().filter { it.isNotBlank() }
            return QueueNote(lines.getOrNull(0)?.takeIf { it != NONE }, lines.getOrNull(1)?.takeIf { it != NONE }, lines.drop(2))
        }
    }
}

/**
 * The messages between Send and the computer. From the tap on a message is a [DraftKey.Sent] record,
 * the only owner of its words, and it stays that until the computer shows it, or its words are a draft
 * again, or the person takes it away. So the app can end at any moment.
 *
 * What an earlier run of the app left is looked up by its id at the computer ([follow]). What is there
 * is done. What is not there comes back: a message that waited goes on when the turn it waited for still
 * runs and else waits for the person ([held]), any other is its chat's draft again and [notes] says why.
 * While nobody can say whether the computer has it, nothing is sent and nothing comes back.
 *
 * Called on the thread [scope] runs on.
 */
class Outbox internal constructor(
    private val drafts: DraftKeeper,
    private val scope: CoroutineScope,
    /** Whether the connection still sends this message by itself. */
    private val holds: suspend (hostId: String, id: String) -> Boolean,
) {
    /** A message of an earlier run. [prompt] is null when it names a skill that cannot be read any more. */
    data class Message(val id: String, val draft: ComposerDraft, val prompt: OutgoingPrompt?)

    /** What a chat's messages of an earlier run wait for: the computer's word on them ([asking]), else the person's. */
    data class Held(val messages: List<Message>, val asking: Boolean)

    /** What this run of the app has sent or queued in one chat. */
    private class Line(val key: DraftKey.Queue, val workspace: HostWorkspace) {
        val ids = LinkedHashSet<String>()

        /** The ones that will be in the queue and are not yet. */
        val coming = LinkedHashSet<String>()
        var behind: String? = null
        var mode: String? = null
        var now = PromptState()
        var job: Job? = null
    }

    /** The record of each message this run knows of. */
    private val keys = HashMap<String, DraftKey.Sent>()

    /** The messages this window sent. Any other is looked up. */
    private val mine = HashSet<String>()

    /** Those of [mine] that a screen shows on their way, and puts back when the computer refuses them. */
    private val onScreen = HashSet<String>()

    /** The messages that are done, while their records may still be on the disk. */
    private val gone = HashSet<String>()

    private val lines = HashMap<DraftKey.Queue, Line>()
    private val written = HashMap<DraftKey.Queue, QueueNote>()

    /** What an earlier run wrote of the queues that are being looked up. */
    private val before = HashMap<DraftKey.Queue, QueueNote>()

    private val windows = MutableStateFlow(0)

    private val _held = MutableStateFlow<Map<DraftKey.Chat, Held>>(emptyMap())

    /** The messages of an earlier run that wait, by chat. */
    val held: StateFlow<Map<DraftKey.Chat, Held>> = _held.asStateFlow()

    private val _notes = MutableStateFlow<Map<DraftKey.Chat, String>>(emptyMap())

    /** Why words came back into a chat's draft, until its screen said it ([noteShown]). */
    val notes: StateFlow<Map<DraftKey.Chat, String>> = _notes.asStateFlow()

    fun noteShown(chat: DraftKey.Chat) = _notes.update { it - chat }

    /**
     * [words] leave the composer of [chat] as the message [id]; when [queued] it waits for the turn
     * [behind]. To be called before the words leave the draft they were in.
     */
    fun put(ws: HostWorkspace, chat: SessionId, id: String, words: ComposerDraft, queued: Boolean = false, behind: TurnId? = null) {
        val key = DraftKey.Sent(ws.hostId, chat.value, id)
        drafts.keep(key, words)
        take(ws, chat, key, queued, behind?.value)
        onScreen += id
    }

    /** The first message of a new chat, kept as [start] until now, is the chat's. Returns once that is on the disk. */
    suspend fun started(ws: HostWorkspace, start: DraftKey.Start, chat: SessionId, id: String, words: ComposerDraft) {
        put(ws, chat, id, words)
        drafts.kept(DraftKey.Sent(ws.hostId, chat.value, id), words)
        drafts.kept(start, ComposerDraft())
    }

    /** The message [id] with [words] goes on in [chat], the session its chat continues in. */
    fun moved(ws: HostWorkspace, id: String, chat: SessionId, words: ComposerDraft) {
        val from = keys[id]
        put(ws, chat, id, words)
        if (from != null && from != keys[id]) drafts.changed(from, ComposerDraft())
    }

    /** The computer has the message [id], or the person took it away, or its words are a draft again. */
    fun done(id: String) {
        val key = keys.remove(id) ?: return
        gone += id
        leave(id)
        hide(id)
        drafts.changed(key, ComposerDraft())
    }

    /**
     * The message [id] did not go out: its [words] are the draft of its chat again, which goes on as [chat],
     * before what is typed there now. False when this is not a message on its way.
     */
    fun giveBack(chat: String, id: String, words: ComposerDraft): Boolean {
        val key = keys[id] ?: return false
        leave(id)
        scope.launch { back(DraftKey.Chat(key.hostId, chat), listOf(id), words, why = null) }
        return true
    }

    private suspend fun back(chat: DraftKey.Chat, ids: List<String>, words: ComposerDraft, why: String?) {
        drafts.giveBack(chat, words)
        // Asked for after the draft that has the words now, so it is written after it.
        ids.forEach(::done)
        if (why != null) _notes.update { it + (chat to why) }
    }

    /** The person sends [chat]'s held message [id]: false when it is not there any more. */
    fun release(ws: HostWorkspace, chat: SessionId, id: String): Boolean {
        val key = keys[id] ?: return false
        if (_held.value[DraftKey.Chat(ws.hostId, chat.value)]?.messages.orEmpty().none { it.id == id }) return false
        take(ws, chat, key, queued = true, behind = null)
        onScreen += id
        hide(id)
        return true
    }

    /** The chat was deleted, and what the disk has of it ([stored]) goes too. */
    internal fun forget(hostId: String, chatId: String, stored: Set<DraftKey>) {
        for (key in stored) {
            if (key !is DraftKey.Sent || key.hostId != hostId || key.chatId != chatId) continue
            keys[key.messageId] = key
            done(key.messageId)
        }
        drafts.changed(DraftKey.Queue(hostId, chatId), ComposerDraft())
    }

    /**
     * A window opened. What the one before it was still doing ended with it, so its messages that are
     * neither at the computer nor in the queue are looked up like those of an earlier run.
     */
    fun newWindow() {
        onScreen.clear()
        for (id in mine.toList()) if (lines.values.none { it.now.has(id) }) leave(id)
        windows.value++
    }

    private fun take(ws: HostWorkspace, chat: SessionId, key: DraftKey.Sent, queued: Boolean, behind: String?) {
        val id = key.messageId
        keys[id] = key
        mine += id
        gone -= id
        val line = lineOf(ws, chat)
        line.ids += id
        if (behind != null) line.behind = behind
        if (queued) line.coming += id
        write(line)
    }

    private fun Line.end() {
        job?.cancel()
        now = PromptState()
        ids.toList().forEach(::leave)
        lines -= key
    }

    private fun lineOf(ws: HostWorkspace, chat: SessionId): Line {
        val key = DraftKey.Queue(ws.hostId, chat.value)
        lines[key]?.let { if (it.workspace === ws) return it else it.end() }
        val line = Line(key, ws)
        lines[key] = line
        line.mode = ws.controls(chat).value.currentModeId
        line.job = scope.launch {
            launch {
                ws.controls(chat).collect {
                    line.mode = it.currentModeId
                    write(line)
                }
            }
            ws.prompt(chat).collect { follow(line, it) }
        }
        return line
    }

    /** Nobody here follows the message [id] any more. Its record says the rest. */
    private fun leave(id: String) {
        mine -= id
        onScreen -= id
        for (line in lines.values) {
            line.coming -= id
            if (line.ids.remove(id)) write(line)
        }
    }

    private fun follow(line: Line, now: PromptState) {
        val was = line.now
        line.now = now
        line.coming.removeAll { now.has(it) }
        // An empty state is a chat that was closed or goes on elsewhere, which says nothing about its messages.
        if (now != PromptState()) line.ids.toList().forEach { settle(line.workspace, it, was, now) }
        // In the queue a message is on its way on no screen.
        now.queued.forEach { onScreen -= it.id }
        now.turnId?.let { line.behind = it.value }
        write(line)
    }

    /** What the way from [was] to [now] says about the message [id]. */
    private fun settle(workspace: HostWorkspace, id: String, was: PromptState, now: PromptState) {
        val key = keys[id] ?: return
        val steered = was.steering.any { it.prompt.id == id }
        when {
            now.steering.any { it.prompt.id == id && it.stage == SteerStage.Taken } -> done(id)
            now.has(id) -> Unit
            // A steer that leaves without coming back to the queue is in the turn.
            steered -> done(id)
            was.turnId?.value != id -> Unit
            now.lastError == null -> done(id)
            id !in onScreen -> {
                leave(id)
                scope.launch { refused(workspace, key, now.lastError?.message ?: CLOSED) }
            }
        }
    }

    /** A turn that failed can have failed with its message or without: only the second one comes back. */
    private suspend fun refused(ws: HostWorkspace, key: DraftKey.Sent, why: String) {
        val words = drafts.load(key) ?: return
        val message = Message(key.messageId, words, prompt = null)
        val there = recorded(ws, sessionsFrom(rowOf(ws, key.chatId), key.chatId), listOf(message), (drafts.savedAt(key) ?: 0) - LOOK_BACK_MS)
        when {
            // Asked again until the computer says it.
            there == null -> windows.value++
            message.isIn(there) -> done(key.messageId)
            else -> back(DraftKey.Chat(key.hostId, key.chatId), listOf(key.messageId), words, why)
        }
    }

    /** Writes the order of what waits, when it changed. What is held for the person must not go on by itself after another end of the app. */
    private fun write(line: Line) {
        val waits = _held.value[DraftKey.Chat(line.key.hostId, line.key.chatId)]?.messages.orEmpty().map { it.id }
        val ids = (waits + line.now.queued.map { it.id } + line.coming).distinct()
        val note = if (ids.isEmpty()) QueueNote() else QueueNote(line.behind.takeIf { waits.isEmpty() }, line.mode, ids)
        if ((written[line.key] ?: QueueNote()) == note) return
        written[line.key] = note
        drafts.keep(line.key, note.record())
    }

    private fun hide(id: String) = _held.update { all ->
        all.mapValues { (_, held) -> held.copy(messages = held.messages.filterNot { it.id == id }) }.filterValues { it.messages.isNotEmpty() }
    }

    private fun hold(chat: DraftKey.Chat, messages: List<Message>, asking: Boolean) = _held.update { all ->
        val left = messages.filter { it.id !in gone && it.id !in mine }
        if (left.isEmpty()) all - chat else all + (chat to Held(left, asking))
    }

    /** Looks up what an earlier run or window left at each computer that is shown. */
    @OptIn(ExperimentalCoroutinesApi::class)
    internal fun follow(workspaces: Flow<HostWorkspace?>) {
        scope.launch {
            combine(workspaces, windows) { ws, _ -> ws }.collectLatest { ws ->
                if (ws == null) return@collectLatest
                // A computer that was left for good took its queues along.
                for (line in lines.values.filter { it.key.hostId == ws.hostId && it.workspace !== ws }) line.end()
                var wait = ASK_AGAIN_MS
                while (!lookUp(ws)) {
                    delay(wait)
                    wait = (wait * 2).coerceAtMost(ASK_SELDOM_MS)
                }
            }
        }
    }

    /** False while the computer has not said of every message whether it has it. */
    private suspend fun lookUp(ws: HostWorkspace): Boolean {
        val answered = _held.value.values.filterNot { it.asking }.flatMapTo(HashSet()) { held -> held.messages.map { it.id } }
        val left = drafts.sentTo(ws.hostId).filter { it.messageId !in mine && it.messageId !in answered && it.messageId !in gone }
        var all = true
        for ((chat, sent) in left.groupBy { it.chatId }) if (!lookUp(ws, chat, sent)) all = false
        return all
    }

    private suspend fun lookUp(ws: HostWorkspace, chatId: String, sent: List<DraftKey.Sent>): Boolean {
        val row = rowOf(ws, chatId)
        val chat = DraftKey.Chat(ws.hostId, row?.id?.value ?: chatId)
        val queue = DraftKey.Queue(ws.hostId, chatId)
        val note = before[queue] ?: QueueNote.of(drafts.load(queue)).also { before[queue] = it }
        val since = sent.mapNotNull { drafts.savedAt(it) }.minOrNull() ?: 0
        val messages = sent.mapNotNull { key ->
            keys[key.messageId] = key
            drafts.load(key)?.let { Message(key.messageId, it, (it.prompt() as? ComposeResult.Ready)?.prompt) }
        }.sortedBy { note.ids.indexOf(it.id) }
        hold(chat, messages, asking = true)
        if (sent.any { holds(ws.hostId, it.messageId.removePrefix(ANSWER)) }) return false
        val there = recorded(ws, sessionsFrom(row, chatId), messages, since - LOOK_BACK_MS) ?: return false
        before -= queue
        // The rest belongs together, whatever changes on the screen meanwhile.
        withContext(NonCancellable) {
            val (got, missing) = messages.filter { it.id !in gone }.partition { it.isIn(there) }
            got.forEach { landed(chat, it) }
            val (waited, others) = missing.partition { it.id in note.ids }
            if (others.isNotEmpty()) back(chat, others.map { it.id }, others.map { it.draft }.reduce(ComposerDraft::backBefore), if (others.any { it.id.startsWith(ANSWER) }) UNSURE else CLOSED)
            val turn = there.lastTurn?.value
            val runs = turn != null && (there.turnActive == true || row?.busy == true)
            if (runs && (turn == note.behind || got.any { it.id == turn }) && seenIn(ws, chat, note.mode)) goOn(ws, chat, waited, turn) else hold(chat, waited, asking = false)
        }
        return true
    }

    /** Whether [chat] still is in the [mode] its person saw when the messages were queued: they go out by themselves in no other one. */
    private suspend fun seenIn(ws: HostWorkspace, chat: DraftKey.Chat, mode: String?): Boolean {
        val id = SessionId(chat.chatId)
        return mode == null || mode == (ws.controls(id).value.currentModeId ?: ws.storedControls(id)?.currentModeId)
    }

    /** The turn they waited for still runs, so they wait on in the queue as if nothing had happened. */
    private suspend fun goOn(ws: HostWorkspace, chat: DraftKey.Chat, messages: List<Message>, behind: String?) {
        val id = SessionId(chat.chatId)
        for (message in messages) {
            val whole = message.prompt?.let { ws.withMentionedChats(it) }
            val agent = ws.readyAgent(id)
            // Without an agent, or with a skill that is gone, the person decides. What comes after it waits too.
            if (agent == null || whole == null) return hold(chat, messages, asking = false)
            val key = keys[message.id] ?: continue
            take(ws, id, key, queued = true, behind)
            hide(message.id)
            val result = ws.submit(id, agent, whole.text, whole.blocks, TurnId(message.id))
            if (result is SubmitResult.Rejected) back(chat, listOf(message.id), message.draft, result.message ?: CLOSED)
        }
    }

    /** The computer has [message]. When the app ended before the words left the field, they go now. */
    private suspend fun landed(chat: DraftKey.Chat, message: Message) {
        val sentAt = keys[message.id]?.let { drafts.savedAt(it) }
        val typedAt = drafts.savedAt(chat)
        if (sentAt != null && typedAt != null && typedAt <= sentAt && drafts.load(chat)?.sameAs(message.draft) == true) drafts.take(chat)
        done(message.id)
    }

    /** What [sessions], one chat, have of [messages]; the last one says what runs. */
    private suspend fun recorded(ws: HostWorkspace, sessions: List<SessionId>, messages: List<Message>, since: Long): Recorded? {
        val wanted = messages.flatMapTo(HashSet()) { listOf("turn:${it.id}", "steer:${it.id}") }
        var all = Recorded(emptySet())
        for (session in sessions) {
            val here = ws.recorded(session, wanted, since) ?: return null
            all = here.copy(keys = all.keys + here.keys)
        }
        return all
    }

    private fun rowOf(ws: HostWorkspace, chatId: String): ChatSummary? =
        ws.chats.value.firstOrNull { row -> row.id.value == chatId || row.chainIds.any { it.value == chatId } }

    /** [chatId] and the sessions the chat went on in since: the message can be in any of them. */
    private fun sessionsFrom(row: ChatSummary?, chatId: String): List<SessionId> =
        (row?.chainIds.orEmpty() + listOfNotNull(row?.id)).distinct().dropWhile { it.value != chatId }.ifEmpty { listOf(SessionId(chatId)) }

    companion object {
        private const val ANSWER = "answer:"

        /** The message id of the words that answer the question [requestId]. No chat shows those under a name of their own. */
        fun answerTo(requestId: String): String = ANSWER + requestId

        private const val CLOSED = "The app was closed before it went out."
        private const val UNSURE = "The app was closed while your answer was on its way. The computer may have it already."
        private const val ASK_AGAIN_MS = 3_000L
        private const val ASK_SELDOM_MS = 30_000L

        private fun Message.isIn(there: Recorded): Boolean = "turn:$id" in there.keys || "steer:$id" in there.keys

        private fun PromptState.has(id: String): Boolean = turnId?.value == id || queued.any { it.id == id } || steering.any { it.prompt.id == id }
    }
}
