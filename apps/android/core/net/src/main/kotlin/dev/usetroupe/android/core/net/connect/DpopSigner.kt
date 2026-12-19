package dev.usetroupe.android.core.net.connect

/**
 * Signs the Connect DPoP proof for `POST /v1/grants` (`infra/connect/src/app.ts:549-594`,
 * `infra/connect/src/crypto.ts:130-173`).
 *
 * The device key lives in `core:crypto` (Android Keystore, one P-256 key per host); this
 * module only formats the claims and hands over the transcript.
 */
interface DpopSigner {
    /**
     * The device public key for the target host: X.509 SPKI DER, base64url without padding
     * (`apps/rune/crates/client/src/device.rs:18-21`). Copied verbatim into the claims.
     */
    val publicSpki: String

    /**
     * Sign [signingInput] with ECDSA P-256 / SHA-256 and return the raw 64-byte r‖s (P1363)
     * signature as base64url without padding.
     */
    suspend fun sign(signingInput: String): String
}
