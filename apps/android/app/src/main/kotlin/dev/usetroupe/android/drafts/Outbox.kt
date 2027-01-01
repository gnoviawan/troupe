package dev.usetroupe.android.drafts

import dev.usetroupe.android.core.data.composer.ComposeResult
import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.LOOK_BACK_MS
import dev.usetroupe.android.core.data.domain.PromptState
import dev.usetroupe.android.core.data.domain.Recorded
import dev.usetroupe.android.core.data.domain.SteerStage
import dev.usetroupe.android.core.data.domain.SubmitResult
import dev.usetroupe.android.core.data.domain.SwitchOutcome
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.ui.ChatViewModel
import dev.usetroupe.android.ui.backBefore
import dev.usetroupe.android.ui.withMentionedChats
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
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
 * While nobody can say whether the computer has it, nothing is sent and nothing comes back. The same is
 * asked about a message of this run that the connection gave up on.
 *
 * Called on the thread [scope] runs on.
 */
class Outbox internal constructor(
    private val drafts: DraftKeeper,
    private val scope: CoroutineScope,
    /** Keeps the connection from sending this message by itself, now or after the next start of the app. False when it is on its way. */
    private val drop: suspend (hostId: String, id: String) -> Boolean,
) {
    /** What a message that is not on its way waits for. */
    enum class Wait {
        /** The computer's word on whether it has the message. */
        Computer,

        /** The person: the computer does not have it. */
        Person,

        /** The person: the computer cannot say whether it has it. */
        Doubt,
    }

    /** A message that is not on its way. */
    data class Message(val id: String, val draft: ComposerDraft, val wait: Wait = Wait.Computer) {
        /** Null when it names a skill that cannot be read any more. */
        val prompt: OutgoingPrompt? by lazy { (draft.prompt() as? ComposeResult.Ready)?.prompt }
    }

    /** What this run of the app has sent or queued in one chat. */
    private class Line(val key: DraftKey.Queue, val workspace: HostWorkspace) {
        val ids = LinkedHashSet<String>()

        /** The ones that will be in the queue and are not yet. */
        val coming = LinkedHashSet<String>()
        var behind: String? = null
        var mode: String? = null
        var now = PromptState()
        val jobs = ArrayList<Job>()
    }

    /** The record of each message this run knows of. */
    private val keys = HashMap<String, DraftKey.Sent>()

    /** The messages this window sent. Any other is looked up. */
    private val mine = HashSet<String>()

    /** Those of [mine] that a screen shows on their way, and puts back when the computer refuses them. */
    private val onScreen = HashSet<String>()

    /** The messages that start another agent for their chat. That goes on when the window closes, and its end says what became of them. */
    private val switching = HashSet<String>()

    /** The answers that are going to their computer. */
    private val submitted = HashSet<String>()

    /** Why the messages that this run could not bring to the computer failed. */
    private val failed = HashMap<String, String>()

    /** The messages that are done, while their records may still be on the disk. */
    private val gone = HashSet<String>()

    private val lines = HashMap<DraftKey.Queue, Line>()
    private val written = HashMap<DraftKey.Queue, QueueNote>()

    /** What an earlier run wrote of the queues that are being looked up. */
    private val before = HashMap<DraftKey.Queue, QueueNote>()

    /** Counts up when there is something new to look up. */
    private val rounds = MutableStateFlow(0)
    private var window: Any? = null

    /** The computer whose chats the window shows. */
    private var shown: HostWorkspace? = null

    private val _held = MutableStateFlow<Map<DraftKey.Chat, List<Message>>>(emptyMap())

    /** The messages that are not on their way, by the chat they were typed in. That one can go on under another name: [heldIn]. */
    val held: StateFlow<Map<DraftKey.Chat, List<Message>>> = _held.asStateFlow()

    /**
     * A message is being sent, waits for its turn or its computer, or is being looked up. One that waits for the
     * person is none of these, nor are the words of an answer that they have not submitted.
     */
    internal val onTheWay: Boolean
        get() {
            val forPerson = _held.value.values.flatten().filter { it.wait != Wait.Computer }.mapTo(HashSet()) { it.id }
            return keys.keys.any { it !in forPerson && it !in gone && (!it.startsWith(ANSWER) || it in submitted) }
        }

    private val _back = MutableSharedFlow<String>()

    /** The messages whose words are a draft again: no screen shows them on their way any more. */
    val back: SharedFlow<String> = _back.asSharedFlow()

    /** Why words came back into a chat's draft, until its screen said it. */
    private val notes = MutableStateFlow<Map<DraftKey.Chat, String>>(emptyMap())

    /** The messages that wait in [chat], whatever its name was when they were typed. */
    fun heldIn(ws: HostWorkspace, chat: SessionId): Flow<List<Message>> = combine(_held, ws.chats) { _, _ -> heldBy(ws, chat) }.distinctUntilChanged()

    /** [heldIn], now. */
    fun heldBy(ws: HostWorkspace, chat: SessionId): List<Message> = namesOf(ws, chat).flatMap { _held.value[it].orEmpty() }

    /** Why words came back into the draft of [chat], until [noteShown]. */
    fun noteIn(ws: HostWorkspace, chat: SessionId): Flow<String?> = combine(notes, ws.chats) { all, _ -> namesOf(ws, chat).firstNotNullOfOrNull(all::get) }

    fun noteShown(ws: HostWorkspace, chat: SessionId) = notes.update { it - namesOf(ws, chat).toSet() }

    /**
     * [words] leave the composer of [chat] as the message [id]; when [queued] it waits for the turn
     * [behind]. To be called before the words leave the draft they were in.
     */
    fun put(ws: HostWorkspace, chat: SessionId, id: String, words: ComposerDraft, queued: Boolean = false, behind: TurnId? = null) {
        take(ws, chat, id, words, queued, behind?.value)
        onScreen += id
    }

    /** [words] are all that the card of the question [requestId] holds of its person's own words now. */
    fun answer(ws: HostWorkspace, chat: SessionId, requestId: String, words: ComposerDraft) {
        val id = answerTo(requestId)
        if (words.isBlank) return done(id)
        put(ws, chat, id, words)
        drafts.keep(DraftKey.Sent(ws.hostId, chat.value, id), words)
    }

    /** The answer to the question [requestId] is going to its computer, until it comes back or is [done]. */
    fun submits(requestId: String) {
        submitted += answerTo(requestId)
    }

    /** The first message of a new chat, kept as [start] until now, is the chat's. Returns once that is on the disk. */
    suspend fun started(ws: HostWorkspace, start: DraftKey.Start, chat: SessionId, id: String, words: ComposerDraft) {
        put(ws, chat, id, words)
        drafts.kept(DraftKey.Sent(ws.hostId, chat.value, id), words)
        drafts.kept(start, ComposerDraft())
    }

    /** The message [id] with [words] goes on in [chat], the session its chat continues in. */
    fun moved(ws: HostWorkspace, id: String, chat: SessionId, words: ComposerDraft) = put(ws, chat, id, words)

    /** The message [id] is about to start another agent for its chat. */
    fun switches(id: String) {
        switching += id
    }

    /** The words of the message [id] are a draft again. */
    fun returned(id: String) {
        val key = keys[id] ?: return
        done(id)
        scope.launch { drop(key.hostId, id.removePrefix(ANSWER)) }
    }

    /** The computer has the message [id], or the person took it away. */
    fun done(id: String) {
        val key = keys.remove(id) ?: return
        gone += id
        failed -= id
        leave(id)
        hide(id)
        drafts.changed(key, ComposerDraft())
    }

    /**
     * The message [id] did not go out: its [words] are the draft of its chat again, which goes on as [chat],
     * before what is typed there now, or [behind] it. False when this is not a message on its way.
     */
    fun giveBack(chat: String, id: String, words: ComposerDraft, behind: Boolean = false): Boolean {
        val key = keys[id] ?: return false
        leave(id)
        scope.launch { back(DraftKey.Chat(key.hostId, chat), listOf(id), words, why = null, behind) }
        return true
    }

    private suspend fun back(chat: DraftKey.Chat, ids: List<String>, words: ComposerDraft, why: String?, behind: Boolean = false) {
        drafts.giveBack(chat, words, behind = behind)
        // Asked for after the draft that has the words now, so it is written after it.
        ids.forEach(::returned)
        ids.forEach { _back.emit(it) }
        if (why != null) notes.update { it + (chat to why) }
    }

    /** The person sends [chat]'s held message [id]: false when it is not there any more. */
    fun release(ws: HostWorkspace, chat: SessionId, id: String): Boolean {
        val message = heldBy(ws, chat).firstOrNull { it.id == id && it.wait != Wait.Computer } ?: return false
        take(ws, chat, id, message.draft, queued = true, behind = null)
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
     * neither at the computer nor in the queue are looked up like those of an earlier run. Only an agent that
     * is starting for a chat goes on. Answers what [closed] wants.
     */
    fun newWindow(): Any {
        onScreen.clear()
        for (id in mine.toList()) if (id !in switching && lines.values.none { it.now.has(id) }) leave(id)
        rounds.value++
        return Any().also { window = it }
    }

    /** The [window] that [newWindow] answered is gone, and no other one has opened: no screen shows a message any more. */
    fun closed(window: Any) {
        if (this.window === window) onScreen.clear()
    }

    /** The message [id] with [words] is on its way in [chat] from now on, whatever that was called before. */
    private fun take(ws: HostWorkspace, chat: SessionId, id: String, words: ComposerDraft, queued: Boolean, behind: String?) {
        val key = DraftKey.Sent(ws.hostId, chat.value, id)
        val from = keys.put(id, key)
        if (from != key) {
            drafts.keep(key, words)
            leave(id)
        }
        if (from != null && from != key) drafts.changed(from, ComposerDraft())
        mine += id
        gone -= id
        failed -= id
        val line = lineOf(ws, chat)
        line.ids += id
        // The mode its person saw. What another device picks later is not that.
        line.mode = ws.controls(chat).value.currentModeId
        if (behind != null) line.behind = behind
        if (queued) line.coming += id
        write(line)
    }

    private fun Line.end() {
        jobs.forEach { it.cancel() }
        now = PromptState()
        ids.toList().forEach(::leave)
        lines -= key
    }

    private fun lineOf(ws: HostWorkspace, chat: SessionId): Line {
        val key = DraftKey.Queue(ws.hostId, chat.value)
        lines[key]?.let { if (it.workspace === ws) return it else it.end() }
        val line = Line(key, ws)
        lines[key] = line
        // Listening before the switch starts: a refusal comes at once, and only once.
        line.jobs += scope.launch(start = CoroutineStart.UNDISPATCHED) { ws.switchOutcomes.collect { if (it.chatId == chat) switched(line, it) } }
        line.jobs += scope.launch { ws.prompt(chat).collect { follow(line, it) } }
        return line
    }

    /** The switch that a message of [line] waited for ended as [outcome]. A screen that shows the message sees to it itself. */
    private suspend fun switched(line: Line, outcome: SwitchOutcome) {
        if (outcome is SwitchOutcome.Cancelled) return
        val id = line.ids.firstOrNull { it in switching && !(it in onScreen && line.workspace === shown) } ?: return
        val key = keys[id] ?: return
        val words = drafts.load(key) ?: return
        if (keys[id] != key) return
        val next = (outcome as? SwitchOutcome.Switched)?.to ?: outcome.chatId
        val why = ChatViewModel.switchFailure(outcome)
        if (why != null) return back(DraftKey.Chat(key.hostId, next.value), listOf(id), words.copy(meant = true), why)
        take(line.workspace, next, id, words, queued = false, behind = null)
        lookAgain(id)
    }

    /** Nobody here knows what became of the message [id]: the computer is asked. */
    private fun lookAgain(id: String) {
        leave(id)
        rounds.value++
    }

    /** Nobody here follows the message [id] any more. Its record says the rest. */
    private fun leave(id: String) {
        mine -= id
        onScreen -= id
        switching -= id
        submitted -= id
        for (line in lines.values) {
            line.coming -= id
            if (line.ids.remove(id)) write(line)
        }
    }

    private fun follow(line: Line, now: PromptState) {
        val was = line.now
        line.now = now
        line.coming.removeAll { now.has(it) }
        if (now != PromptState()) {
            line.ids.toList().forEach { settle(line, it, was, now) }
        } else {
            // The chat was closed, which says nothing about its messages: the queue waits for its person, the others are looked up.
            val left = line.ids.filter { was.has(it) }
            if (left.isNotEmpty()) before[line.key] = QueueNote(mode = line.mode, ids = was.queued.map { it.id })
            left.forEach(::lookAgain)
        }
        // In the queue a message is on its way on no screen.
        now.queued.forEach { onScreen -= it.id }
        now.turnId?.let { line.behind = it.value }
        write(line)
    }

    /** What the way from [was] to [now] says about the message [id]. */
    private fun settle(line: Line, id: String, was: PromptState, now: PromptState) {
        val steered = was.steering.any { it.prompt.id == id }
        val error = now.lastError
        when {
            now.steering.any { it.prompt.id == id && it.stage == SteerStage.Taken } -> done(id)
            now.steering.any { it.prompt.id == id && it.stage == SteerStage.Doubt } -> {
                lookAgain(id)
                line.workspace.cancelQueued(SessionId(line.key.chatId), id)
            }
            now.has(id) -> Unit
            // A steer that leaves without coming back to the queue is in the turn.
            steered -> done(id)
            was.turnId?.value != id -> Unit
            error == null -> done(id)
            // A turn that failed can have failed with its message or without: only the second one comes back.
            // A screen that shows the message puts it back itself when the computer refused it.
            error.unsure || id !in onScreen -> {
                failed[id] = error.message
                lookAgain(id)
            }
            // The screen may show another chat, or not see the refusal before the next message goes out.
            else -> {
                failed[id] = error.message
                scope.launch {
                    delay(SCREEN_MS)
                    if (id in onScreen) lookAgain(id)
                }
            }
        }
    }

    /** Writes the order of what waits, when it changed. What is held for the person must not go on by itself after another end of the app. */
    private fun write(line: Line) {
        val waits = _held.value[DraftKey.Chat(line.key.hostId, line.key.chatId)].orEmpty()
            .filter { it.wait != Wait.Computer || it.id in before[line.key]?.ids.orEmpty() }.map { it.id }
        val ids = (waits + line.now.queued.map { it.id } + line.coming).distinct()
        val note = if (ids.isEmpty()) QueueNote() else QueueNote(line.behind.takeIf { heldBy(line.workspace, SessionId(line.key.chatId)).isEmpty() }, line.mode, ids)
        if ((written[line.key] ?: QueueNote()) == note) return
        written[line.key] = note
        drafts.keep(line.key, note.record())
    }

    private fun hide(id: String) = _held.update { all ->
        all.mapValues { (_, held) -> held.filterNot { it.id == id } }.filterValues { it.isNotEmpty() }
    }

    /** [messages] wait for [wait] in [chat], next to those there that nobody asks about any more. */
    private fun hold(chat: DraftKey.Chat, messages: List<Message>, wait: Wait) {
        _held.update { all ->
            val rest = all[chat].orEmpty().filter { it.wait != Wait.Computer && messages.none { new -> new.id == it.id } }
            val left = rest + messages.filter { it.id !in gone && it.id !in mine }.map { if (it.wait == wait) it else it.copy(wait = wait) }
            if (left.isEmpty()) all - chat else all + (chat to left)
        }
        lines[DraftKey.Queue(chat.hostId, chat.chatId)]?.let(::write)
    }

    /** Looks up what an earlier run or window left at each computer that is shown. */
    @OptIn(ExperimentalCoroutinesApi::class)
    internal fun follow(workspaces: Flow<HostWorkspace?>) {
        scope.launch {
            combine(workspaces, rounds) { ws, _ -> ws }.collectLatest { ws ->
                shown = ws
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
        val answered = _held.value.values.flatten().filter { it.wait != Wait.Computer }.mapTo(HashSet()) { it.id }
        val records = drafts.sentTo(ws.hostId)
        // The app ended while a message moved to another name of its chat: the older record says the same as the newer one.
        val newest = records.associateBy { it.messageId }
        records.forEach { if (newest[it.messageId] != it) drafts.changed(it, ComposerDraft()) }
        val left = newest.values.filter { it.messageId !in mine && it.messageId !in answered && it.messageId !in gone }.groupBy { it.chatId }
        val asked = left.mapValues { (chat, sent) -> asked(ws, chat, sent) }
        // Which chats go on under which name, and which are gone, only the computer knows.
        if (asked.isNotEmpty() && !ws.chatsLive.value) {
            ws.chatsLive.first { it }
            delay(LIST_SETTLED_MS)
        }
        var all = true
        for ((chat, messages) in asked) if (!lookUp(ws, chat, messages)) all = false
        return all
    }

    /** The messages [sent] of [chatId], which show as asked about from here on. Each is read from the disk once. */
    private suspend fun asked(ws: HostWorkspace, chatId: String, sent: List<DraftKey.Sent>): List<Message> {
        val chat = DraftKey.Chat(ws.hostId, chatId)
        val note = noteOf(DraftKey.Queue(ws.hostId, chatId))
        val shown = _held.value[chat].orEmpty().associateBy { it.id }
        val messages = sent.mapNotNull { key ->
            keys[key.messageId] = key
            shown[key.messageId] ?: drafts.load(key)?.let { Message(key.messageId, it) }
        }.sortedBy { note.ids.indexOf(it.id) }
        hold(chat, messages, Wait.Computer)
        return messages
    }

    private suspend fun noteOf(queue: DraftKey.Queue): QueueNote = before[queue] ?: QueueNote.of(drafts.load(queue)).also { before[queue] = it }

    private suspend fun lookUp(ws: HostWorkspace, chatId: String, messages: List<Message>): Boolean {
        val row = rowOf(ws, chatId)
        val typedIn = DraftKey.Chat(ws.hostId, chatId)
        val chat = DraftKey.Chat(ws.hostId, row?.id?.value ?: chatId)
        val queue = DraftKey.Queue(ws.hostId, chatId)
        val note = noteOf(queue)
        val since = messages.mapNotNull { message -> keys[message.id]?.let { drafts.savedAt(it) } }.minOrNull() ?: 0
        // Before the computer is asked: what the connection lets go of in between can have arrived. A row that
        // nobody sends goes, so that the next start does not send it after its words are a draft.
        val onTheWay = messages.any { !drop(ws.hostId, it.id.removePrefix(ANSWER)) }
        val there = recorded(ws, sessionsFrom(row, chatId), messages, since - LOOK_BACK_MS) ?: return false
        if (rowOf(ws, chatId)?.id != row?.id) return false
        // The rest belongs together, whatever changes on the screen meanwhile.
        return withContext(NonCancellable) {
            val (got, missing) = messages.filter { it.id !in gone && it.id !in mine }.partition { it.isIn(there) }
            got.forEach { landed(chat, it) }
            if (onTheWay) return@withContext missing.isEmpty()
            before -= queue
            val (answers, others) = missing.partition { it.isAnswer }
            val (waited, lost) = others.partition { it.id in note.ids && it.id !in failed }
            val returns = if (there.known) lost + answers else answers
            if (returns.isNotEmpty()) {
                val why = if (answers.isEmpty()) returns.firstNotNullOfOrNull { failed[it.id] } ?: CLOSED else UNSURE
                back(chat, returns.map { it.id }, returns.map { it.draft.copy(meant = !it.isAnswer) }.reduce(ComposerDraft::backBefore), why)
            }
            val turn = there.lastTurn?.value
            val runs = turn != null && (there.turnActive == true || row?.busy == true)
            when {
                !there.known -> hold(typedIn, others, Wait.Doubt)
                runs && (turn == note.behind || got.any { it.id == turn }) && seenIn(ws, chat, note.mode) -> goOn(ws, typedIn, chat, waited, turn)
                else -> hold(typedIn, waited, Wait.Person)
            }
            true
        }
    }

    /** Whether [chat] still is in the [mode] its person saw when the messages were queued: they go out by themselves in no other one. */
    private suspend fun seenIn(ws: HostWorkspace, chat: DraftKey.Chat, mode: String?): Boolean {
        val id = SessionId(chat.chatId)
        return mode == (ws.controls(id).value.currentModeId ?: ws.storedControls(id)?.currentModeId)
    }

    /** The turn they waited for still runs, so [messages], typed in [typedIn], wait on in the queue of [chat] as if nothing had happened. */
    private suspend fun goOn(ws: HostWorkspace, typedIn: DraftKey.Chat, chat: DraftKey.Chat, messages: List<Message>, behind: String?) {
        val id = SessionId(chat.chatId)
        for (message in messages) {
            val whole = message.prompt?.let { ws.withMentionedChats(it) }
            val agent = ws.readyAgent(id)
            // Without an agent, or with a skill that is gone, the person decides. What comes after it waits too.
            if (agent == null || whole == null) return hold(typedIn, messages, Wait.Person)
            if (message.id !in keys) continue
            take(ws, id, message.id, message.draft, queued = true, behind)
            hide(message.id)
            val result = ws.submit(id, agent, whole.text, whole.blocks, TurnId(message.id))
            if (result is SubmitResult.Rejected) back(chat, listOf(message.id), message.draft.copy(meant = true), result.message ?: CLOSED)
        }
    }

    /** The computer has [message]. When the app ended before the words left the field, they go now. */
    private suspend fun landed(chat: DraftKey.Chat, message: Message) {
        val sentAt = keys[message.id]?.let { drafts.savedAt(it) }
        val typedAt = drafts.savedAt(chat)
        if (sentAt != null && typedAt != null && typedAt <= sentAt && drafts.load(chat)?.sameAs(message.draft) == true) drafts.take(chat)
        done(message.id)
    }

    /** What [sessions], one chat, have of [messages]; the last one says what runs. Null when one of them could not be asked. */
    private suspend fun recorded(ws: HostWorkspace, sessions: List<SessionId>, messages: List<Message>, since: Long): Recorded? {
        val wanted = messages.flatMapTo(HashSet()) { listOf("turn:${it.id}", "steer:${it.id}") }
        var all = Recorded(emptySet())
        for (session in sessions) {
            val here = ws.recorded(session, wanted, since) ?: return null
            all = here.copy(keys = all.keys + here.keys, known = all.known && here.known)
        }
        return all
    }

    private fun rowOf(ws: HostWorkspace, chatId: String): ChatSummary? =
        ws.chats.value.firstOrNull { row -> row.id.value == chatId || row.chainIds.any { it.value == chatId } }

    /** [chatId] and the sessions the chat went on in since: the message can be in any of them. */
    private fun sessionsFrom(row: ChatSummary?, chatId: String): List<SessionId> =
        (row?.chainIds.orEmpty() + listOfNotNull(row?.id)).distinct().dropWhile { it.value != chatId }.ifEmpty { listOf(SessionId(chatId)) }

    /** The names of [chat] on this computer, the oldest first. */
    private fun namesOf(ws: HostWorkspace, chat: SessionId): List<DraftKey.Chat> =
        (rowOf(ws, chat.value)?.chainIds.orEmpty() + chat).distinct().map { DraftKey.Chat(ws.hostId, it.value) }

    companion object {
        private const val ANSWER = "answer:"

        /** The message id of the words that answer the question [requestId]. No chat shows those under a name of their own. */
        fun answerTo(requestId: String): String = ANSWER + requestId

        private const val CLOSED = "The app was closed before it went out."
        private const val UNSURE = "The app was closed while your answer was on its way. The computer may have it already."
        /** So long a screen has for a message that was refused. */
        private const val SCREEN_MS = 2_000L
        private const val ASK_AGAIN_MS = 3_000L
        private const val ASK_SELDOM_MS = 30_000L

        /** The list says that it is there a moment before it has the chats. */
        private const val LIST_SETTLED_MS = 1_000L

        private val Message.isAnswer: Boolean get() = id.startsWith(ANSWER)

        private fun Message.isIn(there: Recorded): Boolean = "turn:$id" in there.keys || "steer:$id" in there.keys

        private fun PromptState.has(id: String): Boolean = turnId?.value == id || queued.any { it.id == id } || steering.any { it.prompt.id == id }
    }
}
