package dev.usetroupe.android.core.net.connect

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder

/** `GET /v1/meta` (`infra/connect/src/app.ts:283-292`). Public: no session, safe to call. */
@Serializable
data class ConnectMeta(
    val connectPublicUrl: String,
    val appPublicUrl: String,
    val issuerPublicSpki: String,
    val defaultMaxHosts: Int,
    val proMaxHosts: Int,
    val devAuthEnabled: Boolean = false,
)

/** The account summary the Worker returns (`infra/connect/src/types.ts:34-42`, token omitted). */
@Serializable
data class ConnectUser(
    val githubUserId: Long,
    val githubLogin: String,
    val avatarUrl: String? = null,
)

/**
 * Plan limits. `/v1/fleet` nests `activeHosts` in the entitlement
 * (`infra/connect/src/app.ts:534-538`); `/v1/me` returns it beside the entitlement
 * (`app.ts:457-473`), so [ConnectAccount.activeHosts] is filled from the root field there.
 */
@Serializable
data class ConnectEntitlement(
    val plan: String,
    val maxHosts: Int,
    val activeHosts: Int = 0,
)

/** `GET /v1/me` (`infra/connect/src/app.ts:457-473`). */
@Serializable
data class ConnectAccount(
    val user: ConnectUser,
    val entitlement: ConnectEntitlement,
    val activeHosts: Int,
    val issuerPublicSpki: String,
)

/**
 * A host route as the Worker emits it (`infra/connect/src/app.ts:486-505`). The list order is
 * the server's: direct routes first, then tunnel, then the relay route last. Never sort it.
 */
@Serializable
data class ConnectRoute(
    val url: String,
    val kind: ConnectRouteKind,
    val source: String = "advertised",
) {
    val isRelay: Boolean get() = kind == ConnectRouteKind.RELAY
}

/** Route kinds the Worker may advertise (`infra/connect/src/types.ts:53-60`). */
@Serializable(with = ConnectRouteKindSerializer::class)
enum class ConnectRouteKind(val wire: String) {
    LAN("lan"),
    TAILNET("tailnet"),
    TUNNEL("tunnel"),
    RELAY("relay"),
    CUSTOM("custom"),
    CLOUDFLARED("cloudflared"),
    CONNECT_RELAY("connect_relay"),
    UNKNOWN("unknown"),
    ;

    companion object {
        fun fromWire(raw: String): ConnectRouteKind =
            ConnectRouteKind.entries.firstOrNull { it.wire == raw } ?: UNKNOWN
    }
}

/** Decodes an unknown route kind instead of failing the whole fleet reply. */
object ConnectRouteKindSerializer : KSerializer<ConnectRouteKind> {
    override val descriptor: SerialDescriptor =
        PrimitiveSerialDescriptor("dev.usetroupe.android.core.net.connect.ConnectRouteKind", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: ConnectRouteKind) {
        encoder.encodeString(value.wire)
    }

    override fun deserialize(decoder: Decoder): ConnectRouteKind = ConnectRouteKind.fromWire(decoder.decodeString())
}

/**
 * One fleet host (`infra/connect/src/app.ts:506-533`). [publicSpki] is the pinned host key;
 * the short fingerprint is `b64url(SHA-256(SPKI)[0..16])` and is derived in `core:crypto`.
 * `repos` is deliberately not modelled: this unit does not need it and the JSON is lenient.
 */
@Serializable
data class FleetHost(
    val hostId: String,
    val displayName: String,
    val publicSpki: String,
    val e2eeOnly: Boolean = false,
    val online: Boolean = false,
    val relayConnected: Boolean = false,
    val lastSeenAtMs: Long = 0,
    val managedHostname: String? = null,
    val routes: List<ConnectRoute> = emptyList(),
) {
    /** The relay route, which the Worker always appends last (`app.ts:500-504`). */
    val relayRoute: ConnectRoute? get() = routes.firstOrNull { it.isRelay }

    /** Every route except relay, in server order. */
    val directRoutes: List<ConnectRoute> get() = routes.filterNot { it.isRelay }
}

/** A headless host link waiting for approval (`infra/connect/src/app.ts:539-547`). */
@Serializable
data class PendingHostRequest(
    val requestId: String,
    val code: String,
    val hostId: String,
    val displayName: String,
    val createdAtMs: Long,
    val expiresAtMs: Long,
)

/** `GET /v1/fleet` (`infra/connect/src/app.ts:475-546`). */
@Serializable
data class ConnectFleet(
    val user: ConnectUser,
    val entitlement: ConnectEntitlement,
    val issuerPublicSpki: String,
    val hosts: List<FleetHost> = emptyList(),
    val pendingRequests: List<PendingHostRequest> = emptyList(),
)

/**
 * `POST /v1/grants` reply (`infra/connect/src/app.ts:588-593`): a five-minute, DPoP-bound
 * enrollment grant to use as the `connectGrant` secret in `authenticate`.
 */
@Serializable
data class EnrollmentGrant(
    val connectGrant: String,
    val expiresAtMs: Long,
    val hostId: String,
    val hostPublicSpki: String,
) {
    override fun toString(): String =
        "EnrollmentGrant(hostId=$hostId, expiresAtMs=$expiresAtMs, connectGrant=<redacted>)"
}

/**
 * A signed-in Connect session. Storage is a separate unit: the caller persists this and passes
 * [sessionToken] back on each authenticated call.
 */
class ConnectSession internal constructor(
    /** `tcs_` + 32 random bytes, valid 30 days, no refresh (`infra/connect/src/types.ts:125`). */
    val sessionToken: String,
    val issuerPublicSpki: String,
    val user: ConnectUser,
    val entitlement: ConnectEntitlement,
) {
    override fun toString(): String =
        "ConnectSession(sessionToken=<redacted>, githubLogin=${user.githubLogin}, " +
            "plan=${entitlement.plan})"
}

/** The first step of browser-poll sign-in (`POST /v1/auth/poll`). */
class SignInStart internal constructor(
    val pollId: String,
    /** Single-use proof of ownership of the poll. Memory only; never logged. */
    val pollSecret: String,
    /** `GET {base}/v1/auth/github/start?poll_ticket=…` to open in a Custom Tab. */
    val startUrl: String,
    val expiresAtMs: Long,
) {
    override fun toString(): String = "SignInStart(pollId=$pollId, expiresAtMs=$expiresAtMs)"
}

/**
 * One poll answer (`GET /v1/auth/poll/{id}`, `infra/connect/src/oauth.ts:594-672`).
 *
 * A user cancellation in the browser currently surfaces as [Expired]: the Worker deletes a
 * cancelled poll and answers 410 `POLL_EXPIRED` (`oauth.ts:584-586, 626-632`). [Denied] exists
 * for a future explicit refusal code (`POLL_DENIED` / `POLL_CANCELLED`); nothing emits it yet.
 */
sealed interface PollState {
    /** Not confirmed in the browser yet. Poll again in 1.5 s, and at once on `onResume`. */
    data object Pending : PollState

    /** Confirmed. This is a one-time claim: the poll row is consumed by this answer. */
    data class Authenticated(val session: ConnectSession) : PollState

    /** Terminal: the poll expired or was cancelled. Start a new sign-in. */
    data object Expired : PollState

    /** Terminal: the request was explicitly refused in the browser. */
    data object Denied : PollState
}
