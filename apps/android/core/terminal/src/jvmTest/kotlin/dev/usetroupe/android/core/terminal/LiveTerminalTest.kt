package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import dev.usetroupe.android.core.net.ws.ConnectionState
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.EnrollmentSecret
import dev.usetroupe.android.core.net.ws.EnrollmentSource
import dev.usetroupe.android.core.net.ws.HostConnection
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.HostPin
import dev.usetroupe.android.core.net.ws.HostRoute
import dev.usetroupe.android.core.net.ws.OkHttpSocketFactory
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.WsResult
import java.io.File
import java.security.MessageDigest
import java.util.Base64
import java.util.UUID
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.junit.Assume.assumeTrue

/**
 * The live lane (`android-e2e.yml` `terminal-live`): a real troupe-server from
 * `apps/android/e2e/server-fixture.ts`. Two devices pair over `/ws` with fresh codes, then sign
 * in on `/terminal/ws` with the credential it issued. The first spawns a shell in the seeded
 * project and runs `echo hello`; the second joins the same PTY and sees it in its replay; a
 * resize reaches the PTY (`stty size`); `exit` ends it on both. Skipped without
 * `TROUPE_E2E_CONTROL`. Screens are written to `TERMINAL_LIVE_OUT` for the evidence artifact.
 */
class LiveTerminalTest {
    private val control = System.getenv("TROUPE_E2E_CONTROL")
    private val http = OkHttpClient()
    private val out = File(System.getenv("TERMINAL_LIVE_OUT") ?: "build/terminal-live").apply { mkdirs() }
    private val closers = mutableListOf<() -> Unit>()

    @Test
    fun echoJoinResizeAndExitOnARealServer() {
        assumeTrue("TROUPE_E2E_CONTROL is not set: the live lane runs in android-e2e.yml", control != null)
        try {
            runBlocking { scenario() }
        } finally {
            closers.reversed().forEach { runCatching { it() } }
        }
    }

    private suspend fun scenario() {
        val state = getJson("/state")
        val port = state["port"]!!.jsonPrimitive.int
        val projectId = state["projects"]!!.jsonArray.first().jsonObject["id"]!!.jsonPrimitive.content
        val base = "http://127.0.0.1:$port"

        val phone = terminalFor(device("phone", base))
        withTimeout(30_000) { phone.state.first { it is TerminalLinkState.Live } }
        assertEquals(TerminalLinkState.Live(write = true), phone.state.value)

        val first = (withTimeout(30_000) { phone.spawn(projectId, 80, 24) }).ok()
        closers += { first.close() }
        awaitScreen(first, "attached") { it.status == TerminalStatus.Live }
        first.input("echo hello\r")
        awaitScreen(first, "echo") { screen -> screen.lines.any { it.text == "hello" } }
        record("1-phone-echo", first)

        val tablet = terminalFor(device("tablet", base))
        withTimeout(30_000) { tablet.state.first { it is TerminalLinkState.Live } }
        val second = (withTimeout(30_000) { tablet.join(projectId, first.terminalId, 80, 24) }).ok()
        closers += { second.close() }
        awaitScreen(second, "join replay") { screen -> screen.lines.any { it.text == "hello" } }
        record("2-tablet-joined", second)

        first.resize(100, 30)
        awaitScreen(first, "local resize") { it.cols == 100 && it.rows == 30 }
        first.input("stty size\r")
        awaitScreen(first, "pty resize") { screen -> screen.lines.any { it.text == "30 100" } }
        awaitScreen(second, "second device sees the same output") { screen -> screen.lines.any { it.text == "30 100" } }
        record("3-phone-resized", first)

        first.input("exit\r")
        awaitScreen(first, "exit") { it.status is TerminalStatus.Exited }
        awaitScreen(second, "exit on the second device") { it.status is TerminalStatus.Exited }
        assertEquals(TerminalStatus.Exited(exitCode = 0, signal = null), first.screen.value.status)
        record("4-phone-exited", first)
        record("4-tablet-exited", second)
    }

    /** Pairs one device over `/ws` with a fresh code and returns its connection, Connected. */
    private suspend fun device(name: String, base: String): HostConnection {
        val pair = postJson("/pair")
        val code = pair["code"]!!.jsonPrimitive.content
        val hostId = pair["hostId"]!!.jsonPrimitive.content
        val pin = HostPin(hostId, hostKey(base, pair["key"]!!.jsonPrimitive.content))
        val store = MemoryCredentials()
        val connection = HostConnection(
            pin = pin,
            route = HostRoute.Direct(base, allowInsecureLan = true),
            identity = DeviceIdentity(SoftwareDeviceSigner.generate(), DeviceId("live-$name-${UUID.randomUUID()}"), "live-$name", name = "Live $name"),
            credentials = store,
            enrollment = EnrollmentSource { if (store.saved == null) EnrollmentSecret.PairingCode(code) else null },
            sockets = OkHttpSocketFactory(http),
        )
        closers += { connection.close() }
        connection.start()
        val connected = withTimeout(30_000) {
            connection.state.first { it is ConnectionState.Connected || it is ConnectionState.Refused }
        }
        assertIs<ConnectionState.Connected>(connected, "$name paired over /ws")
        return connection
    }

    private fun terminalFor(connection: HostConnection): TerminalConnection =
        TerminalConnection.forHost(connection).also { terminal -> closers += { terminal.close() } }

    /**
     * The host key from a `/terminal/ws` challenge, trusted only if it matches the pairing
     * link's `key`: base64 of the first 16 bytes of SHA-256 over the SPKI DER (`auth/pairing.rs:376-382`).
     */
    private suspend fun hostKey(base: String, linkKey: String): String {
        val challenge = CompletableDeferred<String>()
        val socket = http.newWebSocket(
            Request.Builder().url(base.replace("http://", "ws://") + "/terminal/ws").build(),
            object : WebSocketListener() {
                override fun onMessage(webSocket: WebSocket, text: String) {
                    val payload = TroupeJson.parseToJsonElement(text).jsonObject["payload"]?.jsonObject
                    payload?.get("publicSpki")?.jsonPrimitive?.content?.let { challenge.complete(it) }
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    challenge.completeExceptionally(t)
                }
            },
        )
        val spki = try {
            withTimeout(10_000) { challenge.await() }
        } finally {
            socket.close(1000, null)
        }
        // The SPKI travels as base64url (core:net `Base64Url`); the link key may use either alphabet.
        fun normal(value: String) = value.replace('-', '+').replace('_', '/').trimEnd('=')
        val der = Base64.getDecoder().decode(normal(spki).let { it + "=".repeat((4 - it.length % 4) % 4) })
        val digest = MessageDigest.getInstance("SHA-256").digest(der).copyOf(16)
        assertEquals(normal(linkKey), normal(Base64.getEncoder().encodeToString(digest)), "the challenge key matches the pairing link")
        return spki
    }

    private suspend fun awaitScreen(session: TerminalSession, what: String, predicate: (TerminalScreen) -> Boolean) {
        try {
            withTimeout(30_000) { session.screen.first(predicate) }
        } catch (e: kotlinx.coroutines.TimeoutCancellationException) {
            record("timeout-$what", session)
            throw AssertionError("timed out waiting for $what; screen:\n${session.screen.value.text}\nstatus ${session.screen.value.status}", e)
        }
    }

    private fun record(name: String, session: TerminalSession) {
        val screen = session.screen.value
        File(out, "$name.txt").writeText(
            "terminal ${screen.terminalId} ${screen.cols}x${screen.rows} status=${screen.status} cursor=${screen.cursor.col},${screen.cursor.row}\n" +
                screen.text + "\n",
        )
    }

    private fun getJson(path: String): JsonObject = call(Request.Builder().url(control + path).build())

    private fun postJson(path: String): JsonObject =
        call(Request.Builder().url(control + path).post("".toRequestBody("application/json".toMediaType())).build())

    private fun call(request: Request): JsonObject = http.newCall(request).execute().use { response ->
        val body = response.body.string()
        check(response.isSuccessful) { "${request.url} answered ${response.code}: $body" }
        TroupeJson.parseToJsonElement(body).jsonObject
    }

    private class MemoryCredentials : HostCredentialStore {
        @Volatile var saved: HostCredential? = null

        override suspend fun credential(hostId: String): HostCredential? = saved

        override suspend fun saveCredential(hostId: String, credential: HostCredential) {
            saved = credential
        }

        override suspend fun clearTrust(hostId: String, reason: RefusalReason) {
            saved = null
        }
    }
}
