package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.epochMillis
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.model.SessionId
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/**
 * Every domain repository for one host, wired together. Create one per [HostLink] (i.e. per
 * saved host with a live connection) and hand its pieces to the UI:
 *
 * - [projects] and [chats] fill the drawer; [chats] serves every project, so switching the
 *   active project never touches the connection.
 * - [picker] fills the new-chat launcher and each chat's composer controls.
 * - [transcript] opens a chat (cache, tail, live stream) and publishes [TranscriptRepository.liveEvents]
 *   and [TranscriptRepository.turnEnds].
 * - [actions] mutates: new chat, send and queue, stop, permission and question answers, reopen,
 *   and a chat's rename, delete and close, which show in [chats] at once.
 * - [catalogs] is what each agent offers before it has a chat.
 * - [settings] is what the app settings of every device say on this host.
 * - [switches] moves a running chat to another agent; [handoff] builds what the new agent reads.
 *
 * The wiring that is not obvious: the picker's per-chat controls are fed by the transcript's live
 * events and history pages (they are not in `SessionControls`' own stream), the prompt queue is
 * released by the transcript's turn ends, and an answered question leaves the transcript through
 * the actions, and an open chat stops working when the chat list's activity watch says so. Doing
 * that here keeps the classes independently testable.
 */
class HostDomain(
    link: HostLink,
    scope: CoroutineScope,
    hostId: String,
    cache: TranscriptCache? = null,
    pageSize: Int = TranscriptRepository.DEFAULT_PAGE_SIZE,
    clock: () -> Long = ::epochMillis,
    idFactory: () -> String = ::randomUuid,
    handoff: HandoffBuilder = HandoffBuilder.DraftOnly,
    /** This phone's id on the host, once signed in. */
    deviceId: () -> String? = { null },
) {
    val projects: ProjectsRepository = ProjectsRepository(link, scope)

    val chats: ChatsRepository = ChatsRepository(link, scope)

    val agents: AgentsRepository = AgentsRepository(link, scope)

    val picker: PickerRepository = PickerRepository(link, scope)

    val catalogs: AgentCatalogs = AgentCatalogs(link, deviceId, clock)

    val settings: AppSettingsRepository = AppSettingsRepository(link, scope)

    val transcript: TranscriptRepository =
        TranscriptRepository(link, hostId, scope, cache, clock, pageSize, onHistoryPage = picker::seedFromHistory)

    val actions: ChatActions = ChatActions(
        link = link,
        agents = agents,
        picker = picker,
        scope = scope,
        clock = clock,
        idFactory = idFactory,
        turnEnds = transcript.turnEnds,
        hostBusy = { chatId -> chats.chats.value.any { it.id == chatId && it.busy } },
        chats = chats,
        onQuestionSettled = transcript::settleQuestion,
        onElicitationSettled = transcript::settleElicitation,
        onAgentControls = catalogs::keep,
    )

    val switches: AgentSwitches = AgentSwitches(
        link = link,
        agents = agents,
        picker = picker,
        actions = actions,
        chats = chats,
        transcripts = transcript,
        scope = scope,
        handoff = handoff,
        idFactory = idFactory,
    )

    init {
        scope.launch {
            transcript.liveEvents.collect { event -> picker.apply(event.event) }
        }
        scope.launch { chats.busyChats.collect(transcript::onHostActivity) }
    }

    /** Releases every open chat stream; the caller closes the connection itself. */
    fun close() {
        for (chatId in transcript.openChats()) {
            transcript.close(SessionId(chatId))
        }
    }
}
