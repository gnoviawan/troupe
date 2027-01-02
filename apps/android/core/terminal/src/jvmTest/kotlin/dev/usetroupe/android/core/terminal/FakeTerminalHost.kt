package dev.usetroupe.android.core.terminal

import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.crypto.Base64Url
import dev.usetroupe.android.core.net.crypto.DeviceAuthTranscript
import dev.usetroupe.android.core.net.crypto.DeviceChallenge
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import dev.usetroupe.android.core.net.ws.DeviceIdentity
import dev.usetroupe.android.core.net.ws.DeviceSignIn
import dev.usetroupe.android.core.net.ws.FrameSocket
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.HostCredentialStore
import dev.usetroupe.android.core.net.ws.HostPin
import dev.usetroupe.android.core.net.ws.RefusalReason
import dev.usetroupe.android.core.net.ws.SiblingChannel
import dev.usetroupe.android.core.net.ws.SocketChannel
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.core.net.ws.SocketListener
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long

/** One recorded client request. */
data class Recorded(val conn: Int, val id: String, val type: String, val payload: JsonObject, val commandId: String?)

/**
 * An in-memory `/terminal/ws` host speaking the recorded wire (`crates/troupe-protocol/fixtures/
 * terminal-*.json`): signed `authenticate` checked against the `terminal/ws` transcript, a
 * ledger that answers a resent `commandId` once, claims, sequenced output with replay on attach,
 * and `exit` events. Frames are delivered synchronously; the client only queues them.
 */
class FakeTerminalHost(val hostId: String = "host-fixture") : SocketFactory {
    val identity: SoftwareDeviceSigner = SoftwareDeviceSigner.generate()
    val pin: HostPin get() = HostPin(hostId, identity.publicSpki)
    val logEpoch = "17af201e-f292-4df9-8c7d-f6b61cca93ad"

    val urls = mutableListOf<String>()
    val requests = mutableListOf<Recorded>()
    val signatureFailures = mutableListOf<String>()
    val conns = mutableListOf<Conn>()

    var write = true
    var refuseAuth: String? = null
    var answerWrites = true

    /** False: every socket closes as soon as it opens, as when the computer is gone. */
    var reachable = true

    /** False once the shell ended and the host swept it: no listing has it, no claim fits. */
    var keeps = true

    private val output = mutableListOf<Pair<Long, ByteArray>>()
    private val ledger = mutableMapOf<String, String>()
    private val claims = mutableSetOf<String>()
    private var exited = false
    private var exitCode: Int? = null
    val terminalId = "terminal-1795449248103-0"

    fun requests(type: String): List<Recorded> = requests.filter { it.type == type }

    /** A claim the host accepts, as `list_preserved` would hand out. */
    fun issueClaim(claim: String = "e".repeat(64)): String = claim.also { claims += it }

    /** Another connection listed the terminal: every claim given out before is void. */
    fun rotateClaims() = claims.clear()

    override fun open(url: String, headers: Map<String, String>, listener: SocketListener): FrameSocket {
        urls += url
        val conn = Conn(conns.size, listener)
        conns += conn
        listener.onOpen()
        if (!reachable) return conn.also { it.drop() }
        // `WebTerminalAuthChallenge` (terminal.rs:340-345), payload as `handwritten.json` `auth_challenge`.
        conn.push(
            """{"type":"authChallenge","payload":{"version":2,"hostId":"$hostId","publicSpki":"${identity.publicSpki}",""" +
                """"nonce":"${conn.nonce}","expiresAt":30000,"carrier":"terminal/ws"}}""",
        )
        return conn
    }

    /** PTY output: one sequenced chunk, streamed to every attached connection. */
    fun emit(text: String) {
        val bytes = text.encodeToByteArray()
        val seq = (output.lastOrNull()?.first ?: 0) + 1
        output += seq to bytes
        conns.filter { it.open && it.attached }.forEach { it.push(dataFrame(seq, bytes)) }
    }

    fun exit(code: Int) {
        exited = true
        exitCode = code
        conns.filter { it.open && it.attached }.forEach {
            it.push("""{"type":"event","payload":{"type":"exit","terminal_id":"$terminalId","exit_code":$code,"signal":null}}""")
        }
    }

    fun dataFrame(seq: Long, bytes: ByteArray): String =
        """{"type":"data","terminalId":"$terminalId","seq":$seq,"data":[${bytes.joinToString(",") { (it.toInt() and 0xff).toString() }}]}"""

    inner class Conn(val index: Int, private val listener: SocketListener) : FrameSocket {
        val nonce = "nonce-$index"
        var open = true
        var authed = false
        var attached = false

        fun push(text: String) {
            if (open) listener.onText(text)
        }

        fun ok(id: String, data: String) = push("""{"id":"$id","success":true,"data":$data}""")

        fun err(id: String, code: String, message: String = code) = push("""{"id":"$id","success":false,"error":"$message","code":"$code"}""")

        fun drop(code: Int = 1001) {
            if (!open) return
            open = false
            listener.onClosed(code, "")
        }

        override fun send(text: String): Boolean {
            if (!open) return false
            val obj = TroupeJson.parseToJsonElement(text).jsonObject
            val id = obj["id"]!!.jsonPrimitive.content
            val type = obj["type"]!!.jsonPrimitive.content
            val payload = obj["payload"]?.jsonObject ?: JsonObject(emptyMap())
            val commandId = obj["commandId"]?.jsonPrimitive?.content
            requests += Recorded(index, id, type, payload, commandId)
            handle(this, id, type, payload, commandId)
            return true
        }

        override fun close(code: Int, reason: String) {
            open = false
        }
    }

    private fun handle(c: Conn, id: String, type: String, payload: JsonObject, commandId: String?) {
        if (type != "authenticate" && !c.authed) return c.err(id, "UNAUTHORIZED", "Unauthorized")
        if (commandId != null) ledger[commandId]?.let { return c.push(it.replace("\"id\":\"LEDGER\"", "\"id\":\"$id\"")) }
        when (type) {
            "authenticate" -> authenticate(c, id, payload)
            "spawn" -> {
                val claim = "c".repeat(64)
                claims += claim
                answer(c, id, commandId, """{"id":"$terminalId","shell":"/bin/bash","cwd":"/work/alpha","pid":4242,"cols":${payload.int("cols")},"rows":${payload.int("rows")},"claim":"$claim"}""")
            }
            "attach" -> {
                if (payload.str("claim") !in claims) return c.err(id, "UNAUTHORIZED", "Unauthorized")
                val lastSeq = payload["lastSeq"]?.jsonPrimitive?.long ?: 0
                val reset = payload.str("logEpoch")?.let { it != logEpoch } ?: false
                val floor = if (reset) 0 else lastSeq
                val chunks = output.filter { it.first > floor }.joinToString(",") { (seq, bytes) ->
                    """{"seq":$seq,"data":[${bytes.joinToString(",") { (it.toInt() and 0xff).toString() }}]}"""
                }
                val latest = output.lastOrNull()?.first ?: 0
                val snapshot = """{"cwd":"/work/alpha","gitBranch":null,"gitStatus":null,"exitCode":${exitCode ?: "null"},"exited":$exited}"""
                c.push("""{"type":"replay","terminalId":"$terminalId","chunks":[$chunks],"gap":false,"reset":$reset,"logEpoch":"$logEpoch","latestSeq":$latest,"snapshot":$snapshot}""")
                c.attached = true
                c.ok(id, """{"id":"$terminalId","shell":"/bin/bash","cwd":"/work/alpha","pid":4242,"cols":80,"rows":24,"latestSeq":$latest,"gap":false,"reset":$reset,"logEpoch":"$logEpoch","snapshot":$snapshot}""")
            }
            "write" -> {
                if (!answerWrites) return
                answer(c, id, commandId, "null")
                val data = payload.str("data").orEmpty()
                if (data == "exit\r") exit(0) else emit(data.replace("\r", "\r\n") + echoOf(data))
            }
            // Only a connection that is attached may end the terminal.
            "kill" -> if (c.attached) answer(c, id, commandId, "null") else c.err(id, "UNAUTHORIZED", "Unauthorized")
            "resize", "detach", "set_visibility" -> answer(c, id, commandId, "null")
            "list_preserved" -> {
                if (!keeps) return c.ok(id, """{"projectId":"${payload.str("projectId")}","terminals":[]}""")
                val claim = "d".repeat(64)
                claims += claim
                c.ok(id, """{"projectId":"${payload.str("projectId")}","terminals":[{"id":"$terminalId","shell":"/bin/bash","cwd":"/work/alpha","pid":4242,"cols":80,"rows":24,"claim":"$claim","hasLiveAttachment":true}]}""")
            }
            else -> c.err(id, "NOT_IMPLEMENTED")
        }
    }

    /** What the shell prints after the typed line: `echo X` prints X. */
    private fun echoOf(data: String): String {
        val line = data.trimEnd('\r')
        return if (line.startsWith("echo ")) line.removePrefix("echo ") + "\r\n$ " else "$ "
    }

    private fun answer(c: Conn, id: String, commandId: String?, data: String) {
        val reply = """{"id":"LEDGER","success":true,"data":$data}"""
        if (commandId != null) ledger[commandId] = reply
        c.push(reply.replace("\"id\":\"LEDGER\"", "\"id\":\"$id\""))
    }

    private fun authenticate(c: Conn, id: String, payload: JsonObject) {
        val transcript = DeviceAuthTranscript.build(
            DeviceChallenge(2, hostId, AuthCarrier.TerminalWs, c.nonce),
            payload.str("credential").orEmpty(),
            payload.str("publicSpki").orEmpty(),
        )
        val verified = runCatching {
            EcdsaP1363.verify(P256.parseSpki(payload.str("publicSpki")!!), transcript.encodeToByteArray(), Base64Url.decode(payload.str("signature")!!))
        }.getOrDefault(false)
        if (!verified) {
            signatureFailures += id
            return c.err(id, "AUTH_INVALID_SIGNATURE")
        }
        refuseAuth?.let { return c.err(id, it) }
        c.authed = true
        // Fixture `ws-reply.json` `authenticate` shape: the signed reply `/terminal/ws` answers too (terminal_ws.rs:917-925).
        c.ok(
            id,
            """{"version":2,"host":{"id":"$hostId","displayName":"Fixture host","publicSpki":"${identity.publicSpki}","generation":1},""" +
                """"device":{"id":"${payload.str("deviceId")}","approval":"approved","access":"full-control"},""" +
                """"capabilities":{"write":$write,"hostLocal":false},"protocolVersion":7}""",
        )
    }

    /** A device enrolled with this host: its own key and stored credential. */
    fun device(name: String): SiblingChannel {
        val signer = SoftwareDeviceSigner.generate()
        val store = object : HostCredentialStore {
            override suspend fun credential(hostId: String) = HostCredential(DeviceId("device-$name"), "cred-$name")

            override suspend fun saveCredential(hostId: String, credential: HostCredential) = Unit

            override suspend fun clearTrust(hostId: String, reason: RefusalReason) = Unit
        }
        val identity = DeviceIdentity(signer, DeviceId("install-$name"), "client-$name")
        return SiblingChannel(pin, SocketChannel.TerminalWs, DeviceSignIn(pin, identity, store), this)
    }
}

/** The value of an Ok result; anything else fails the test with what it was. */
fun <T> WsResult<T>.ok(): T = (this as? WsResult.Ok<T>)?.value ?: throw AssertionError("expected Ok, got $this")

private fun JsonObject.str(key: String): String? = this[key]?.jsonPrimitive?.content

private fun JsonObject.int(key: String): Int = this[key]!!.jsonPrimitive.content.toInt()
