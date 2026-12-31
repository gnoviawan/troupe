package dev.usetroupe.android.hosts

import dev.usetroupe.android.core.model.AuthChallenge
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsEventBatch
import dev.usetroupe.android.core.net.ws.DisconnectReason
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.core.net.ws.SocketListener
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Reads the key a host signs its `authChallenge` with, for a direct pairing link to a host this
 * device has never pinned. The link carries only the key's fingerprint (`key=`,
 * `src-tauri/src/web/auth/pairing.rs` `pairing_url`); the caller must check the returned key
 * against it before trusting it, as the web app does inside its handshake
 * (`src/renderer/lib/device-auth.ts` `hostFingerprint(challenge.publicSpki)`).
 *
 * The probe sends nothing: it opens `/ws`, waits for `auth_required` + `authChallenge`
 * (`challenge.rs` `payload()`: `version`, `hostId`, `publicSpki`, `nonce`, `expiresAt`, `carrier`;
 * fixture `crates/troupe-protocol/fixtures/handwritten.json`), then closes.
 */
class HostKeyProbe(private val sockets: SocketFactory, private val timeoutMs: Long = 5_000) {
    suspend fun challenge(baseUrl: String): AuthChallenge? {
        val url = baseUrl.trimEnd('/').replaceFirst(Regex("^http", RegexOption.IGNORE_CASE), "ws") + "/ws"
        val result = CompletableDeferred<AuthChallenge?>()
        val socket = runCatching { sockets.open(url, emptyMap(), Listener(result)) }.getOrElse { return null }
        return try {
            withTimeoutOrNull(timeoutMs) { result.await() }
        } finally {
            socket.close(NORMAL_CLOSURE, "")
        }
    }

    private class Listener(private val result: CompletableDeferred<AuthChallenge?>) : SocketListener {
        override fun onOpen() = Unit

        override fun onText(text: String) {
            val frame = runCatching { WsCodec.decodeServerFrame(text) }.getOrNull() ?: return
            val events = when (frame) {
                is WsEvent -> listOf(frame)
                is WsEventBatch -> frame.events
                else -> return
            }
            events.firstNotNullOfOrNull { (runCatching { it.decode() }.getOrNull() as? SessionEvent.AuthChallengeReceived)?.challenge }
                ?.let(result::complete)
        }

        override fun onFailure(reason: DisconnectReason) {
            result.complete(null)
        }

        override fun onClosed(code: Int, reason: String) {
            result.complete(null)
        }
    }

    private companion object {
        const val NORMAL_CLOSURE = 1000
    }
}
