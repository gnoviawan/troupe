package dev.usetroupe.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ListAnswer
import dev.usetroupe.android.core.design.againWithPhoneClock
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.ChatTurnEnd
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.platform.epochMillis
import dev.usetroupe.android.feature.projects.shell.ChatFilter
import dev.usetroupe.android.feature.projects.shell.DiffStat
import dev.usetroupe.android.feature.projects.shell.HomeAnswer
import dev.usetroupe.android.feature.projects.shell.HomeInput
import dev.usetroupe.android.feature.projects.shell.HomeModel
import dev.usetroupe.android.feature.projects.shell.HomeOrder
import dev.usetroupe.android.feature.projects.shell.HomeUi
import dev.usetroupe.android.feature.projects.shell.HomeView
import dev.usetroupe.android.feature.projects.shell.Said
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellUiState
import dev.usetroupe.android.session.HostWorkspace
import dev.usetroupe.android.session.LinkState
import dev.usetroupe.android.session.SessionPort
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Which chats failed, by the turn that did. Only the details say it, and the count on the Chats tab needs it on every tab. */
class KnownFailures {
    private val _turns = MutableStateFlow<Map<SessionId, ChatTurnEnd?>>(emptyMap())
    val turns: StateFlow<Map<SessionId, ChatTurnEnd?>> = _turns.asStateFlow()

    /** Nothing in [details] is an older computer, or one that did not answer yet: what is known stays. */
    fun learn(details: Map<SessionId, ChatDetail>, chats: List<ChatSummary>) {
        if (details.isEmpty()) return
        val ends = chats.associate { it.id to it.turnEnd }
        _turns.value = details.filterValues { it.failure != null }.mapValues { (id, _) -> ends[id] }
    }
}

/**
 * What Home lists, and the answers given on it. The computer sends what each chat asks and does only
 * while someone collects [state] or [followFailures], so not while a chat is on the screen.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class HomeViewModel(
    private val sessions: SessionPort,
    shell: Flow<ShellUiState>,
    projectChanges: Flow<Map<String, DiffStat>>,
    private val failures: KnownFailures,
    private val seen: SeenComputers,
    private val clock: () -> Long = ::epochMillis,
    /** A list of 500 chats is laid out off the main thread. */
    compute: CoroutineContext = Dispatchers.Default,
) : ViewModel() {
    private val answers = MutableStateFlow<Map<String, HomeAnswer>>(emptyMap())
    private val now = MutableStateFlow(clock())

    private class Details(val byChat: Map<String, ChatDetail>, val coming: Boolean)

    private val details: Flow<Details> = sessions.workspace.flatMapLatest { ws ->
        if (ws == null) {
            flowOf(Details(emptyMap(), coming = false))
        } else {
            val patient = flow {
                // Room for what never comes would be one more thing that moves: only for a computer that said it before.
                if (seen.of(ws.hostId).saysWhatChatsAsk) {
                    emit(true)
                    sessions.links.first { it[ws.hostId] is LinkState.Connected }
                    delay(DETAILS_MS)
                    if (ws.chatDetails.value.isEmpty() && ws.chats.value.any { it.needsYou }) seen.learn(ws.hostId) { it.copy(saysWhatChatsAsk = false) }
                }
                emit(false)
            }
            combine(ws.chatDetails, ws.chats, patient, ::Triple)
                .onEach { (details, chats) ->
                    if (details.isNotEmpty()) seen.learn(ws.hostId) { it.copy(saysWhatChatsAsk = true) }
                    failures.learn(details, chats)
                }
                .map { (details, _, waits) -> Details(details.mapKeys { it.key.value }, coming = waits && details.isEmpty()) }
        }
    }

    private val canAnswer = combine(sessions.links, sessions.activeHostId) { links, id -> ShellMapping.canWrite(id?.let(links::get)) }

    /** The computer reads them only while By project shows them. */
    private val changes = shell.map { it.homeView == HomeView.ByProject && it.filter == ChatFilter.All }
        .distinctUntilChanged()
        .flatMapLatest { if (it) projectChanges else flowOf(emptyMap()) }

    val state: StateFlow<HomeUi> = flow {
        var order = HomeOrder()
        emitAll(
            combine(shell, combine(details, changes, ::Pair), answers, canAnswer, now) { shell, (details, changes), answers, canAnswer, now ->
                HomeInput(
                    chats = shell.chats,
                    projects = shell.projects,
                    nowMs = now,
                    filter = shell.filter,
                    view = shell.homeView,
                    changes = changes,
                    loaded = shell.loaded,
                    computer = shell.host?.name,
                    away = shell.link.state in AWAY,
                    canAnswer = canAnswer,
                    details = details.byChat,
                    detailsComing = details.coming,
                    answers = answers,
                )
            }
                .distinctUntilChanged()
                .againWithPhoneClock()
                .map { input -> HomeModel.build(input, order).also { order = it.order } },
        )
    }
        .flowOn(compute)
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(STOP_AFTER_MS), HomeUi())

    /** Learns which chats failed. Any page with the tab bar calls it while it shows, for the count on the Chats tab. */
    suspend fun followFailures() = details.collect {}

    /** Reads the clock again, so `now` and `5m` move on. Home calls it each minute it shows. */
    fun tick() {
        now.value = clock()
    }

    /** Allows or rejects the request on the card. */
    fun answer(chatId: String, requestId: String, allow: Boolean) {
        val ws = sessions.workspace.value ?: return
        val ask = ws.chatDetails.value[SessionId(chatId)]?.ask?.takeIf { it.requestId == requestId } ?: return
        val option = if (allow) ask.allowOption ?: return else ask.rejectOption
        if (answers.value[chatId] is HomeAnswer.Told) return
        val words = when {
            !allow -> "Rejected"
            option?.kind == PermissionOptionKind.AllowOnce -> "Allowed once"
            else -> "Allowed"
        }
        tell(chatId, ask, Said(words, if (allow) Said.Icon.Allowed else Said.Icon.Rejected))
        viewModelScope.launch {
            val read = launch { delay(READ_MS) }
            val slow = launch {
                delay(SLOW_MS)
                tell(chatId, ask, Said("Still sending your answer", Said.Icon.Waiting))
            }
            val result = ws.answerPermissionAsk(ask, option)
            slow.cancel()
            when (result) {
                ListAnswer.Done -> {
                    read.join()
                    settle(ws, chatId, ask)
                }
                ListAnswer.Gone -> {
                    tell(chatId, ask, Said("Answered elsewhere, or not needed any more", Said.Icon.Allowed))
                    delay(READ_LONG_MS)
                    settle(ws, chatId, ask)
                }
                ListAnswer.Lost -> fail(chatId, ask, "No reply came back. Your answer may not have arrived.")
                ListAnswer.NotAllowed -> fail(chatId, ask, "This phone is not allowed to answer.", answerable = false)
                is ListAnswer.Refused -> fail(chatId, ask, result.message ?: "The computer did not take the answer.")
            }
        }
    }

    private fun tell(chatId: String, ask: ChatAsk, said: Said) = answers.update { it + (chatId to HomeAnswer.Told(ask, said)) }

    private fun fail(chatId: String, ask: ChatAsk, problem: String, answerable: Boolean = true) =
        answers.update { it + (chatId to HomeAnswer.Failed(ask, problem, answerable)) }

    /** The chat goes on at once; the computer's own word about it follows, and from then on that counts. */
    private suspend fun settle(ws: HostWorkspace, chatId: String, ask: ChatAsk) {
        val settled = HomeAnswer.Settled(ask)
        answers.update { it + (chatId to settled) }
        delay(MOVE_MS)
        val id = SessionId(chatId)
        withTimeoutOrNull(BELIEVE_MS) {
            combine(ws.chats, ws.chatDetails) { chats, details ->
                val asked = details[id]?.ask
                if (asked != null) asked.requestId != ask.requestId else chats.none { it.id == id && it.needsYou }
            }.first { it }
        }
        answers.update { if (it[chatId] === settled) it - chatId else it }
    }

    private companion object {
        val AWAY = setOf(ScopeLink.Offline, ScopeLink.NeedsYou, ScopeLink.NotAllowed)

        /** What was chosen stays on the card this long. */
        const val READ_MS = 800L
        const val READ_LONG_MS = 1_800L
        const val SLOW_MS = 3_000L

        /** What a chat asks is here in a moment, or it does not come. */
        const val DETAILS_MS = 3_000L

        /** The chat's way down to Working. */
        const val MOVE_MS = 400L

        /** Without the computer's word for this long the chat shows what the computer last said. */
        const val BELIEVE_MS = 10_000L
        const val STOP_AFTER_MS = 5_000L
    }
}
