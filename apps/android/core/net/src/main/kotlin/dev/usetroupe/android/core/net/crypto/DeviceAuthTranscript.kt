package dev.usetroupe.android.core.net.crypto

import java.security.GeneralSecurityException

/**
 * Where a device challenge was issued. The carrier picks the transcript prefix: the `/ws`
 * `authenticate` signs `troupe-auth-v2`, the HTTP device session signs `troupe-http-auth-v1`.
 * Sources: host `src-tauri/src/web/auth/challenge.rs` `transcript`, Rune `device.rs`
 * `transcript`.
 */
enum class AuthCarrier(val wire: String, val transcriptPrefix: String) {
    Ws("ws", "troupe-auth-v2"),
    Http("http", "troupe-http-auth-v1"),
}

/**
 * The part of a host challenge a device signs. [hostPublicSpki] is the host key the challenge
 * claims (the `/ws` `authChallenge.publicSpki`); the HTTP challenge carries none.
 */
class DeviceChallenge(
    val hostId: String,
    val carrier: AuthCarrier,
    val nonce: String,
    val hostPublicSpki: String? = null,
) {
    override fun toString(): String = "DeviceChallenge(hostId=$hostId, carrier=${carrier.wire}, nonce=<redacted>)"
}

/** The pinned host key differs from the one the challenge names: re-pair, never sign. */
class HostKeyChangedException : GeneralSecurityException("host public key changed")

object DeviceAuthTranscript {
    /**
     * The byte-exact transcript (sign its UTF-8 bytes):
     * `{prefix}\n{hostId}\n{carrier}\n{nonce}\n{b64url(SHA-256(secret))}\n{b64url(SHA-256(devicePublicSpki))}`.
     * Both digests hash the UTF-8 strings, not decoded bytes. [secret] is the payload's single
     * `credential`, `pairingCode`, `connectGrant` or `token`.
     */
    fun build(challenge: DeviceChallenge, secret: String, devicePublicSpki: String): String =
        listOf(
            challenge.carrier.transcriptPrefix,
            challenge.hostId,
            challenge.carrier.wire,
            challenge.nonce,
            digest(secret),
            digest(devicePublicSpki),
        ).joinToString("\n")

    /**
     * Signs [challenge] for [secret], returning the base64url P1363 `signature` field. Throws
     * [HostKeyChangedException] when [pinnedHostPublicSpki] is set and the challenge names a
     * different host key (Rune `sign_device_challenge`).
     */
    fun sign(
        signer: DeviceSigner,
        challenge: DeviceChallenge,
        secret: String,
        pinnedHostPublicSpki: String? = null,
    ): String {
        if (pinnedHostPublicSpki != null && challenge.hostPublicSpki != pinnedHostPublicSpki) {
            throw HostKeyChangedException()
        }
        return signer.signBase64Url(build(challenge, secret, signer.publicSpki).encodeToByteArray())
    }

    private fun digest(value: String): String = Base64Url.encode(sha256(value.encodeToByteArray()))
}
