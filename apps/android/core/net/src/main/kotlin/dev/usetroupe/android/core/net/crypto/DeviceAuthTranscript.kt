package dev.usetroupe.android.core.net.crypto

import java.security.GeneralSecurityException

/**
 * Where a device challenge was issued. The carrier picks the transcript prefix: `http` signs
 * `troupe-http-auth-v1`, every other carrier signs `troupe-auth-v2`. The host issues `ws` on
 * `/ws`, `terminal/ws` on `/terminal/ws` and `http` for the HTTP device session.
 * Sources: host `src-tauri/src/web/auth/challenge.rs:42-44` `transcript`,
 * `src-tauri/src/web/terminal_ws.rs:319-325`, Rune `device.rs` `transcript`.
 */
enum class AuthCarrier(val wire: String, val transcriptPrefix: String) {
    Ws("ws", "troupe-auth-v2"),
    TerminalWs("terminal/ws", "troupe-auth-v2"),
    Http("http", "troupe-http-auth-v1"),
    ;

    companion object {
        /** The carrier a challenge's `carrier` field names, or null for one the host never issues. */
        fun fromWire(wire: String): AuthCarrier? = entries.firstOrNull { it.wire == wire }
    }
}

/**
 * The part of a host challenge a device signs. [version] is the challenge payload's `version`;
 * only [SUPPORTED_VERSION] is signed. [hostPublicSpki] is the host key the challenge claims (the
 * `/ws` `authChallenge.publicSpki`); the HTTP challenge carries none.
 */
class DeviceChallenge(
    val version: Int,
    val hostId: String,
    val carrier: AuthCarrier,
    val nonce: String,
    val hostPublicSpki: String? = null,
) {
    override fun toString(): String =
        "DeviceChallenge(version=$version, hostId=$hostId, carrier=${carrier.wire}, nonce=<redacted>)"

    companion object {
        const val SUPPORTED_VERSION = 2
    }
}

/**
 * The host and key fingerprint a pairing link names (`host=` and `key=` in its fragment).
 * Until the device holds the host key, this is what a challenge must match before the pairing
 * code is signed (Rune `device.rs` `Pairing`).
 */
class PairingPin(val hostId: String, val fingerprint: String) {
    override fun toString(): String = "PairingPin(hostId=$hostId, fingerprint=$fingerprint)"
}

/** The challenge names a host key other than the pinned one: re-pair, never sign. */
open class HostKeyChangedException(message: String = "host public key changed") : GeneralSecurityException(message)

/**
 * The challenge does not match the pairing link: the link, not saved trust, is the mismatch
 * (Rune `DeviceAuth::pairing_mismatches`).
 */
class PairingMismatchException : HostKeyChangedException("challenge does not match the pairing link")

/** A challenge version this client does not sign (Rune `payload_for` refuses anything but 2). */
class UnsupportedChallengeVersionException(val version: Int) :
    GeneralSecurityException("unsupported device challenge version $version")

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
     * Signs [challenge] for [secret], returning the base64url P1363 `signature` field. Every
     * signing path goes through here, so it holds the checks Rune runs before signing:
     *
     * - [UnsupportedChallengeVersionException] unless the challenge is version 2.
     * - [HostKeyChangedException] when [pinnedHostPublicSpki] is set and the challenge names a
     *   different key. A challenge that names no key (the HTTP carrier) passes: its transcript
     *   does not cover the key, and Rune fills it from the same pin (`session.rs:419-426`).
     * - [PairingMismatchException] when [pairingPin] is set and the challenge is for another host,
     *   names no key, or names a key whose fingerprint differs (`device.rs:505-512`). This is
     *   the only check on a first pairing, when no key is stored yet.
     */
    fun sign(
        signer: DeviceSigner,
        challenge: DeviceChallenge,
        secret: String,
        pinnedHostPublicSpki: String? = null,
        pairingPin: PairingPin? = null,
    ): String {
        if (challenge.version != DeviceChallenge.SUPPORTED_VERSION) {
            throw UnsupportedChallengeVersionException(challenge.version)
        }
        val challengeKey = challenge.hostPublicSpki
        if (pinnedHostPublicSpki != null && challengeKey != null && challengeKey != pinnedHostPublicSpki) {
            throw HostKeyChangedException()
        }
        if (pairingPin != null) {
            val matches = challenge.hostId == pairingPin.hostId &&
                challengeKey != null &&
                HostFingerprint.matches(challengeKey, pairingPin.fingerprint)
            if (!matches) throw PairingMismatchException()
        }
        return signer.signBase64Url(build(challenge, secret, signer.publicSpki).encodeToByteArray())
    }

    private fun digest(value: String): String = Base64Url.encode(sha256(value.encodeToByteArray()))
}
