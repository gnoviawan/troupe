package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.WatchPayload
import dev.usetroupe.android.core.model.WatchRevision
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchFrame
import kotlinx.coroutines.channels.SendChannel
import kotlinx.coroutines.launch

/**
 * Live watches (protocol.md §3.2; `crates/troupe-protocol/src/ws/watch.rs`). The host queues
 * the full state before the reply; `n` is 1 for the state and rises by one per frame, and a new
 * `hostEpoch` means the host restarted. A delta out of sequence, or `{"resync": true}`, re-sends
 * `watch` for fresh state (React `watch-client.ts:163-168`). Every watch is re-sent after a
 * reconnect, and the fresh state replaces what the collector had (React step 4).
 */
internal class WatchRegistry(private val host: LinkHost) {
    private class Entry(val key: WatchPayload) {
        val collectors = mutableListOf<SendChannel<WatchUpdate>>()
        var revision: WatchRevision? = null
    }

    private val entries = LinkedHashMap<WatchPayload, Entry>()

    fun register(key: WatchPayload, collector: SendChannel<WatchUpdate>) {
        val entry = entries.getOrPut(key) { Entry(key) }
        entry.collectors += collector
        // Watching the same (watch, scope) again replaces the subscription and sends fresh state to all.
        host.authedLink()?.let { send(it, entry) }
    }

    fun unregister(key: WatchPayload, collector: SendChannel<WatchUpdate>) {
        val entry = entries[key] ?: return
        entry.collectors -= collector
        if (entry.collectors.isNotEmpty()) return
        entries.remove(key)
        val link = host.authedLink() ?: return
        link.scope.launch { host.call(link, WsMethods.Unwatch.request(host.nextRequestId(), key), host.timing.watchMs) }
    }

    fun resendAll(link: Link) {
        entries.values.forEach { send(link, it) }
    }

    fun onFrame(link: Link, frame: WsWatchFrame) {
        val entry = entries[WatchPayload(frame.watch, frame.scope)] ?: return
        when (frame) {
            is WsWatchFrame.State -> entry.revision = frame.revision
            is WsWatchFrame.Delta -> {
                // Null while a re-sent watch waits for its state frame: that state supersedes this delta.
                val last = entry.revision ?: return
                val inSequence = last.hostEpoch == frame.revision.hostEpoch &&
                    frame.revision.n == last.n + 1
                val update = frame.decode()
                if (!inSequence || update == WatchUpdate.Resync) {
                    send(link, entry)
                    return
                }
                entry.revision = frame.revision
                emit(entry, update)
                return
            }
        }
        emit(entry, frame.decode())
    }

    private fun emit(entry: Entry, update: WatchUpdate) {
        entry.collectors.forEach { it.trySend(update) }
    }

    private fun send(link: Link, entry: Entry) {
        entry.revision = null
        link.scope.launch { host.call(link, WsMethods.Watch.request(host.nextRequestId(), entry.key), host.timing.watchMs) }
    }
}
