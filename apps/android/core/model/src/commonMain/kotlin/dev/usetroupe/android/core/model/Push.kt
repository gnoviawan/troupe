package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlin.jvm.JvmInline

/**
 * `push.config` reply (`crates/troupe-protocol/src/ws/push.rs`). [publicKey] is the computer's
 * VAPID key: P-256 uncompressed, base64url without padding.
 */
@Serializable
data class PushConfigReply(val publicKey: String, val supported: Boolean = false)

/** The receiver's keys (RFC 8291), base64url without padding. */
@Serializable
data class PushKeys(val p256dh: String, val auth: String) {
    override fun toString(): String = "PushKeys(<set>)"
}

@Serializable
data class PushSubscription(val endpoint: String, val keys: PushKeys) {
    override fun toString(): String = "PushSubscription(<set>)"
}

/**
 * `push.subscribe` request. [origin] is the web address the host writes into each message's link:
 * `https` with no path. [hideContent] has the host leave the chat title and the command out.
 */
@Serializable
data class PushSubscribePayload(val subscription: PushSubscription, val origin: String, val hideContent: Boolean)

@Serializable
data class PushSubscribeReply(val id: String)

@Serializable
data class PushUnsubscribePayload(val id: String)

/** What a push message is about (`src-tauri/src/web/push/payload.rs`); a newer host may add kinds. */
@Serializable
@JvmInline
value class PushKind(val value: String) {
    companion object {
        val TurnFinished = PushKind("turn-finished")
        val PermissionNeeded = PushKind("permission-needed")
        val QuestionWaiting = PushKind("question-waiting")
        val DevicePaired = PushKind("device-paired")
        val DeviceChangesRequested = PushKind("device-changes-requested")
    }
}

/**
 * The decrypted body of one push message. [eventId] is the turn, request or question id;
 * [chatId] is absent for the device kinds. `url`, `actions` and `answerToken` are the web app's.
 */
@Serializable
data class PushPayload(
    val v: Int,
    val eventId: String,
    val hostId: String,
    val chatId: String? = null,
    val kind: PushKind,
    val title: String,
    val body: String,
) {
    companion object {
        const val VERSION: Int = 1

        /** Null for bytes that are no message of this version. */
        fun decode(json: String): PushPayload? =
            runCatching { TroupeJson.decodeFromString(serializer(), json) }.getOrNull()?.takeIf { it.v == VERSION }
    }
}

/** The host's Web Push requests. View access is enough for each of them. */
object PushMethods {
    val Config = WsMethod(WsRequestType("push.config"), Empty.serializer(), PushConfigReply.serializer())

    val Subscribe = WsMethod(WsRequestType("push.subscribe"), PushSubscribePayload.serializer(), PushSubscribeReply.serializer())

    val Unsubscribe = WsMethod(WsRequestType("push.unsubscribe"), PushUnsubscribePayload.serializer(), Empty.serializer())
}
