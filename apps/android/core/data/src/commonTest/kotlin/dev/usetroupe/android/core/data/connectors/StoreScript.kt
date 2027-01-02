package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.FakeHostLink
import dev.usetroupe.android.core.data.domain.Fixtures
import dev.usetroupe.android.core.model.CONNECTORS_STORE_KEY
import dev.usetroupe.android.core.model.StoreReadPayload
import dev.usetroupe.android.core.model.StoreReadReply
import dev.usetroupe.android.core.model.StoreWatchState
import dev.usetroupe.android.core.model.StoreWritePayload
import dev.usetroupe.android.core.model.StoreWriteReply
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsRequestType
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.serialization.json.JsonElement

/**
 * The host's shared store for the connector list, as `src-tauri/src/web/store/lww.rs` keeps it: the whole
 * list is one field, so a write over an old revision changes nothing and still answers ok, with the
 * value it kept. [others] are lists other devices write right before the next writes of this phone,
 * and the answers to the next [lostAnswers] writes never arrive.
 */
internal class StoreScript(private val link: FakeHostLink, initial: String) {
    var value: JsonElement = Fixtures.json(initial)
    var revision = 7L
    val others = ArrayDeque<String>()
    var lostAnswers = 0

    init {
        link.on(WsRequestType.StoreRead) { payload ->
            check((payload as StoreReadPayload).key == CONNECTORS_STORE_KEY)
            WsResult.Ok(StoreReadReply(value, revision))
        }
        link.on(WsRequestType.StoreWrite) { payload ->
            others.removeFirstOrNull()?.let {
                value = Fixtures.json(it)
                revision++
            }
            val write = payload as StoreWritePayload
            val fresh = write.baseRevision == revision
            if (fresh) {
                value = write.value
                revision++
            }
            if (lostAnswers-- > 0) WsResult.Failed(RequestFailure.Closed) else WsResult.Ok(StoreWriteReply(revision, value, merged = !fresh))
        }
    }

    suspend fun watch() = link.watchFlow(WsWatchName.Store, CONNECTORS_STORE_KEY).emit(WatchUpdate.Store(StoreWatchState(true, value)))

    companion object {
        const val FILES = """{"id":"stdio","type":"stdio","name":"Files","command":"npx","args":["-y","files"],"env":[{"name":"KEY","value":"sk-1"}],"enabled":true,"color":"teal"}"""
        const val API = """{"id":"http","type":"http","name":"HTTP API","url":"https://example.com/mcp","enabled":true}"""
        const val EVENTS = """{"id":"sse","type":"sse","name":"Events","url":"https://example.com/sse","enabled":false}"""
        const val STRANGE = """{"id":"later","type":"grpc","name":"From a newer app"}"""

        fun list(vararg entries: String) = """{"_version":1,"savedBy":"desktop","data":[${entries.joinToString()}]}"""
    }
}
