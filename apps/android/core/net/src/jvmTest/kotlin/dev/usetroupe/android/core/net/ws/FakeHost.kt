package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.DeviceAuthenticatePayload
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsRequest
import dev.usetroupe.android.core.net.crypto.AuthCarrier
import dev.usetroupe.android.core.net.crypto.Base64Url
import dev.usetroupe.android.core.net.crypto.DeviceAuthTranscript
import dev.usetroupe.android.core.net.crypto.DeviceChallenge
import dev.usetroupe.android.core.net.crypto.EcdsaP1363
import dev.usetroupe.android.core.net.crypto.P256
import dev.usetroupe.android.core.net.crypto.SoftwareDeviceSigner
import java.util.Collections
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull

/**
 * A scripted Troupe host. Frame shapes are the contract fixtures in
 * `crates/troupe-protocol/fixtures` (labels cited at each builder) with ids substituted.
 * Default handlers answer `authenticate` (verifying the device signature against the
 * transcript), `ping`, `get_auth_status`, `watch`, `unwatch`, `subscribe` (replaying the
 * session log after the cursor) and `recover_session_snapshot`. Tests override [handlers].
 */
internal class FakeHost(
    val hostId: String = "host-fixture",
    val identity: SoftwareDeviceSigner = SoftwareDeviceSigner.generate(),
) {
    val pin: HostPin get() = HostPin(hostId, identity.publicSpki)

    val connections: MutableList<Conn> = Collections.synchronizedList(mutableListOf())

    /** Send `authChallenge` after `auth_required`. */
    @Volatile var sendChallenge = true

    /** The host key the challenge and the reply claim. */
    @Volatile var claimedSpki: String? = null

    /** `authenticate` refusal code, or null to accept. */
    @Volatile var refuseAuth: String? = null

    @Volatile var approval = "approved"
    @Volatile var approvalCode: String? = null
    @Volatile var write = true
    @Volatile var access = "full-control"

    /** `changesRequested` / `canRequestChanges` of the `authenticate` reply (`payloads.rs`). */
    @Volatile var changesRequested = false
    @Volatile var canRequestChanges = false
    @Volatile var issueCredential: String? = null

    /** Answers to `get_auth_status`, consumed in order; the last one repeats. */
    val authStatuses: MutableList<String> = Collections.synchronizedList(mutableListOf())

    val logEpoch = "e07754a6-7529-42cf-9d37-1f82a4298cc2"
    val watchEpoch = "b1c572ea-d855-41f1-99b8-bf68415f970d"

    /** Per-session durable log: event JSON by seq. */
    val logs: MutableMap<String, MutableList<Pair<Long, String>>> = Collections.synchronizedMap(mutableMapOf())

    val handlers: MutableMap<String, (Conn, WsRequest) -> Unit> = Collections.synchronizedMap(mutableMapOf())

    /** Every authenticate payload, verified. */
    val authPayloads: MutableList<DeviceAuthenticatePayload> = Collections.synchronizedList(mutableListOf())

    val signatureFailures: MutableList<String> = Collections.synchronizedList(mutableListOf())

    fun append(sessionId: String, seq: Long, json: String) {
        logs.getOrPut(sessionId) { mutableListOf() } += seq to json
    }

    fun head(sessionId: String): Long = logs[sessionId]?.maxOfOrNull { it.first } ?: 0

    fun requests(type: String): List<WsRequest> = connections.toList().flatMap { c -> c.requests.filter { it.type.value == type } }

    inner class Conn(
        private val out: (String) -> Unit,
        private val closer: (Int, String) -> Unit,
    ) {
        val requests: MutableList<WsRequest> = Collections.synchronizedList(mutableListOf())
        val lifecycle: MutableList<String> = Collections.synchronizedList(mutableListOf())
        val nonce: String = Base64Url.encode(ByteArray(32).also { java.security.SecureRandom().nextBytes(it) })

        @Volatile var closed = false

        fun push(json: String) {
            if (!closed) out(json)
        }

        fun ok(id: String, payload: String) = push("""{"id":"$id","ok":true,"payload":$payload}""")

        fun err(id: String, code: String, message: String = code) =
            push("""{"id":"$id","ok":false,"err":{"code":"$code","message":"$message"}}""")

        fun close(code: Int, reason: String = "") {
            if (closed) return
            closed = true
            closer(code, reason)
        }

        /** Fixture `ws-event.json` `auth_required`, then `authChallenge` (`handwritten.json` `auth_challenge` shape). */
        fun onOpen() {
            push("""{"sid":null,"seq":0,"type":"auth_required","payload":{}}""")
            if (sendChallenge) {
                val spki = claimedSpki ?: identity.publicSpki
                push(
                    """{"sid":null,"seq":0,"type":"authChallenge","payload":{"version":2,"hostId":"$hostId",""" +
                        """"publicSpki":"$spki","nonce":"$nonce","expiresAt":30000,"carrier":"ws"}}""",
                )
            }
        }

        fun onText(text: String) {
            val obj = TroupeJson.parseToJsonElement(text).jsonObject
            if ("id" !in obj) {
                lifecycle += obj["type"]!!.jsonPrimitive.content
                return
            }
            val request = WsCodec.decodeRequest(obj)
            requests += request
            val handler = handlers[request.type.value] ?: defaults[request.type.value]
            handler?.invoke(this, request)
        }
    }

    private val defaults: Map<String, (Conn, WsRequest) -> Unit> = mapOf(
        "authenticate" to { c, r -> authenticate(c, r) },
        "ping" to { c, r -> c.ok(r.id, "{}") },
        "get_auth_status" to { c, r ->
            val next = synchronized(authStatuses) {
                if (authStatuses.size > 1) authStatuses.removeAt(0) else authStatuses.firstOrNull() ?: "pending"
            }
            // Fixture `ws-reply.json` `get_auth_status`.
            c.ok(r.id, """{"deviceId":"device-pending","approval":"$next","access":"view-only"}""")
        },
        "watch" to { c, r ->
            val watch = r.payload.jsonObject["watch"]!!.jsonPrimitive.content
            c.push(watchState(watch, 1))
            // Fixture `ws-reply.json` `watch`.
            c.ok(r.id, """{"watch":"$watch","scope":"","revision":{"hostEpoch":"$watchEpoch","n":1}}""")
        },
        "unwatch" to { c, r ->
            val watch = r.payload.jsonObject["watch"]!!.jsonPrimitive.content
            c.ok(r.id, """{"watch":"$watch","scope":""}""")
        },
        "subscribe" to { c, r -> subscribe(c, r) },
        "recover_session_snapshot" to { c, r -> snapshot(c, r) },
    )

    fun subscribe(c: Conn, r: WsRequest, pendingPermissions: String = "[]") {
        val payload = r.payload.jsonObject
        val sid = payload["sessionId"]!!.jsonPrimitive.content
        val lastSeq = (payload["lastSeq"] as? JsonPrimitive)?.longOrNull
        if (lastSeq != null) {
            logs[sid].orEmpty().filter { it.first > lastSeq }.sortedBy { it.first }.forEach { c.push(it.second) }
        }
        // Fixture `ws-reply.json` `subscribe`.
        c.ok(
            r.id,
            """{"sessionId":"$sid","replayed":0,"logEpoch":"$logEpoch","headSeq":${head(sid)},""" +
                """"pendingPermissions":$pendingPermissions,"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}""",
        )
    }

    fun snapshot(c: Conn, r: WsRequest) {
        val sid = r.payload.jsonObject["sessionId"]!!.jsonPrimitive.content
        val events = logs[sid].orEmpty().sortedBy { it.first }.joinToString(",") { it.second }
        val head = head(sid)
        // Fixture `ws-reply.json` `recover_session_snapshot`.
        c.ok(
            r.id,
            """{"sessionId":"$sid","watermark":$head,"headSeq":$head,"logEpoch":"$logEpoch","events":[$events],""" +
                """"pendingPermissions":[],"pendingQuestions":[],"pendingElicitations":[],"pendingMcpInstalls":[]}""",
        )
    }

    private fun authenticate(c: Conn, r: WsRequest) {
        val payload = WsMethods.AuthenticateDevice.decodePayload(r)
        authPayloads += payload
        val secret = payload.credential ?: payload.connectGrant ?: payload.pairingCode ?: payload.token
        val transcript = DeviceAuthTranscript.build(
            DeviceChallenge(2, hostId, AuthCarrier.Ws, c.nonce),
            secret.orEmpty(),
            payload.publicSpki.orEmpty(),
        )
        val verified = runCatching {
            EcdsaP1363.verify(
                P256.parseSpki(payload.publicSpki!!),
                transcript.encodeToByteArray(),
                Base64Url.decode(payload.signature!!),
            )
        }.getOrDefault(false)
        if (!verified) {
            signatureFailures += r.id
            c.err(r.id, "AUTH_INVALID_SIGNATURE")
            return
        }
        refuseAuth?.let {
            c.err(r.id, it)
            return
        }
        val deviceId = if (payload.credential != null) payload.deviceId?.value else "device-approved"
        val credential = issueCredential?.let { ""","credential":"$it"""" }.orEmpty()
        val code = approvalCode?.let { ""","approvalCode":"$it"""" }.orEmpty()
        val changes = (if (changesRequested) ""","changesRequested":true""" else "") +
            (if (canRequestChanges) ""","canRequestChanges":true""" else "")
        val spki = claimedSpki ?: identity.publicSpki
        // Fixture `ws-reply.json` `authenticate.device`, host id and key substituted.
        c.ok(
            r.id,
            """{"version":2,"host":{"id":"$hostId","displayName":"Fixture host","publicSpki":"$spki","generation":1},""" +
                """"device":{"id":"$deviceId","approval":"$approval","access":"$access"},""" +
                """"capabilities":{"write":$write,"hostLocal":false},"protocolVersion":7$credential$code$changes}""",
        )
    }

    /** Fixture `ws-watch.json` `projects.state` / `projects.delta` shape. */
    fun watchState(watch: String, n: Long, projects: String = PROJECT_A): String =
        """{"type":"watch","watch":"$watch","scope":"","revision":{"hostEpoch":"$watchEpoch","n":$n},"reset":true,""" +
            """"state":{"projects":[$projects]}}"""

    fun watchDelta(watch: String, n: Long, projects: String = "$PROJECT_A,$PROJECT_B", epoch: String = watchEpoch): String =
        """{"type":"watch","watch":"$watch","scope":"","revision":{"hostEpoch":"$epoch","n":$n},"delta":{"projects":[$projects]}}"""

    companion object {
        const val AGENT = "e57cf051-ca37-42f1-ba67-7be8bfeb93c0"
        const val PROJECT_A =
            """{"id":"fixture-proj-a","name":"proj-a","color":"blue","path":"/fixture/work/proj-a","isArchived":false,"isDefault":false}"""
        const val PROJECT_B =
            """{"id":"fixture-proj-b","name":"proj-b","color":"green","path":"/fixture/work/proj-w","isArchived":false,"isDefault":false}"""

        /** Fixture `ws-event.json` `user_prompt`. */
        fun userPrompt(sid: String, seq: Long, turnId: String = "fixture-turn-1") =
            """{"sid":"$sid","seq":$seq,"type":"user_prompt","payload":{"agentId":"$AGENT","sessionId":"$sid",""" +
                """"turnId":"$turnId","content":[{"type":"text","text":"record fixtures"}]}}"""

        /** Fixture `ws-event.json` `message_chunk`. */
        fun chunk(sid: String, seq: Long, text: String = "chunk-$seq") =
            """{"sid":"$sid","seq":$seq,"type":"message_chunk","payload":{"agentId":"$AGENT","sessionId":"$sid",""" +
                """"role":"agent","content":{"type":"text","text":"$text"}}}"""

        /** Fixture `ws-event.json` `prompt_complete`. */
        fun promptComplete(sid: String, seq: Long, turnId: String = "fixture-turn-1") =
            """{"sid":"$sid","seq":$seq,"type":"prompt_complete","payload":{"agentId":"$AGENT","sessionId":"$sid",""" +
                """"stopReason":"end_turn","turnId":"$turnId"}}"""

        /** Fixture `ws-event.json` `permission_request` payload. */
        fun permissionPayload(sid: String, requestId: String) =
            """{"agentId":"$AGENT","sessionId":"$sid","requestId":"$requestId","toolCall":{"toolCallId":"fake-perm-fake-ask-1",""" +
                """"kind":"execute","status":"pending","title":"npm test -- auth"},"options":[{"optionId":"allow-once",""" +
                """"name":"Allow once","kind":"allow_once"}],"turnId":"fixture-turn-1"}"""

        /** Fixture `handwritten.json` `permission_resolved`. */
        fun permissionResolved(sid: String, seq: Long, requestId: String) =
            """{"sid":"$sid","seq":$seq,"type":"permission_resolved","payload":{"agentId":"$AGENT","sessionId":"$sid",""" +
                """"requestId":"$requestId","answeredBy":"claude-code"}}"""

        /** Fixture `ws-frame.json` `heartbeat`. */
        const val HEARTBEAT = """{"type":"heartbeat"}"""
    }
}

/** A credential store that records what the socket does with it. */
internal class RecordingCredentialStore(initial: HostCredential? = HostCredential(DeviceId("device-approved"), "cred-0")) :
    HostCredentialStore {
    @Volatile var stored: HostCredential? = initial
    val saved: MutableList<HostCredential> = Collections.synchronizedList(mutableListOf())
    val cleared: MutableList<RefusalReason> = Collections.synchronizedList(mutableListOf())

    override suspend fun credential(hostId: String): HostCredential? = stored

    override suspend fun saveCredential(hostId: String, credential: HostCredential) {
        saved += credential
        stored = credential
    }

    override suspend fun clearTrust(hostId: String, reason: RefusalReason) {
        cleared += reason
        stored = null
    }
}

internal fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.content
