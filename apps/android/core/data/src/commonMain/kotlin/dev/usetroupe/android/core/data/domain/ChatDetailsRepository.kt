package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.DataLog
import dev.usetroupe.android.core.data.simpleNameOf
import dev.usetroupe.android.core.model.ChatDetail
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsWatchName
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.stateIn

/**
 * What each chat asks, does and last said, by the `chat_details` watch. The watch runs only while
 * someone collects [details]. An older computer does not know it, and then [details] stays empty:
 * `chat_activity` ([ChatSummary.activity]) is all there is to show.
 */
class ChatDetailsRepository(link: HostLink, scope: CoroutineScope) {
    val details: StateFlow<Map<SessionId, ChatDetail>> = flow {
        var held = emptyMap<SessionId, ChatDetail>()
        link.watch(WsWatchName.ChatDetails).collect { update ->
            when (update) {
                is WatchUpdate.ChatDetails ->
                    held = update.state.sessions.filterValues { !it.isEmpty }.mapKeys { SessionId(it.key) }
                is WatchUpdate.ChatDetailsChanged -> {
                    val detail = update.delta.detail
                    held = if (detail.isEmpty) held - update.delta.sessionId else held + (update.delta.sessionId to detail)
                }
                is WatchUpdate.Malformed -> DataLog.warn("chat_details frame did not decode: ${update.reason}")
                else -> Unit
            }
            emit(held)
        }
    }
        .catch { failure -> DataLog.warn("chat_details watch ended: ${simpleNameOf(failure)}") }
        // Nothing is kept once the watch stops: a request answered since would still look open.
        .stateIn(scope, SharingStarted.WhileSubscribed(STOP_AFTER_MS, replayExpirationMillis = 0), emptyMap())

    private companion object {
        /** Long enough to outlive a turn of the phone. */
        const val STOP_AFTER_MS = 5_000L
    }
}
