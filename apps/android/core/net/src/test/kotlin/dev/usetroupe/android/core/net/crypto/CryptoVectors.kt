package dev.usetroupe.android.core.net.crypto

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPair
import java.security.spec.ECPrivateKeySpec

/**
 * Literal vectors.
 *
 * - [Rust] is copied from the Rust tests; byte equality is the contract.
 * - [Fixed] is a deterministic relay session: fixed private scalars stand in for the random
 *   keys the Rust E2EE tests generate. `apps/android/tools/crypto-vectors/generate.py` computes
 *   every byte with OpenSSL (Python `cryptography`) and RFC 6979 deterministic ECDSA; run it
 *   with `--check` after editing this block. The tests only require the signatures to verify,
 *   as with the Rust vectors, since the Kotlin signer is randomized.
 */
object CryptoVectors {
    object Rust {
        /** `src-tauri/src/web/auth/challenge_tests.rs` `KEY`, Rune `device_tests.rs` `PUBLIC_SPKI`. */
        const val PUBLIC_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q"

        /** `challenge_tests.rs` `SIGNATURE`, Rune `device_tests.rs` `WS_SIGNATURE`. */
        const val WS_SIGNATURE =
            "-FT-MZbHoou16DqxTQXNjlAzM5erWKxZnFtFN_AqfHm1iHMQZ7r01psIRV0PCn6nVkP3YfWC97amguJQo2Al5w"

        /** `challenge_tests.rs` `literal_http_signature_vector`, Rune `HTTP_SIGNATURE`. */
        const val HTTP_SIGNATURE =
            "IxyR7kYxos3So-C8FIgOr3pjIbMg5Biwgas-lCdvygPDWpSCU1yOQdyYQxifnQZi1S5RiaGYkFef5K8e-CIekA"

        /** A second valid device key from `challenge_tests.rs` `typed_refusals`. */
        const val OTHER_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEfPJ7GI0DT36KUjgDBLUaw8CJaeJ38hs1pgtI_EdmmXgHd1UQ247QQCk9msafdDDbun2t5jzpgimeBLedInhz0Q"

        const val WS_TRANSCRIPT =
            "troupe-auth-v2\nhost\nws\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo"

        const val HTTP_TRANSCRIPT =
            "troupe-http-auth-v1\nhost\nhttp\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo"

        /** `pairing_tests.rs` `pairing_url_uses_literal_fingerprint_and_replaces_share_fragment`. */
        const val PUBLIC_SPKI_FINGERPRINT = "XNJS-wzokyQ2-vjM0QQJgQ"
    }

    object Fixed {
        const val HOST_ID = "host-rune"
        const val CHANNEL_ID = "chan-42"

        const val HOST_D = "50cfed527552b22162f5751f710303b19ce363c92e6c132988de64a7ab884a67"
        const val HOST_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEISIYhsdl3i5Fe7kHdHvQmB_GgRLiZ_OU6PuQxEE7s_Mn34wSyxLCXdT7aDETUgMyCaL7gnrUjyvCgegFA1kB_g"

        const val HOST_EPHEMERAL_D = "3e6155c550ff53df3f9b1df78c0ada345f1caf23351e27f452da6abdeec82521"
        const val HOST_EPHEMERAL_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVkqkWNsMfjmPIWoY6owskuPWXSsffigeDH9J9TPHk9Aw3FaGzca2w-B2_VcEm4Wfu4jRI-Cac8MirS3GX_n8vQ"

        const val CLIENT_EPHEMERAL_D = "33e9f8651f46cef45abfa6e8764bb5892b8a832bf709e3bd1b67f08bae7e105f"
        const val CLIENT_EPHEMERAL_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEZcTmFLquKimQjRglyLSh7mfCgiZGfeAr7cD3iE9Zx0NJdfHV0HjwqlsscYpBgLxETv_AVOibKcDobCu55hUVRw"

        const val DEVICE_D = "15065961267b5c277ab7955a2f11a44ee16080a773cd54cf78bf96ae3b2b2839"
        const val DEVICE_SPKI =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAENcJntlmwTpMEnMRdZSyFM3BTbjdmV1LtTmmFlCKmMN-xR3EXIF0GYLcI-YCkL0ro45W3BZqhWfeZOJ2z6b1u1g"

        /** The host identity's signature over the hello transcript. */
        const val HELLO_SIGNATURE =
            "DLncT5koLs9L5ZxIiVAPqaJk9uK78y3BAtHBGtHus6-xKAXPQM0jgRLSCSC_DNxZQap0ZoDZ6cXDHUEu072XiQ"

        const val SHARED_SECRET = "3c59efd19f5f5acc9dd53040c8a3b8ca3a8cbda07b6d543b226e94d609c47e56"
        const val C2H_KEY = "7255b70fc1dc4495063aefdb27133ed367a8db3e02d53d0b4277a47b8fbae7df"
        const val H2C_KEY = "3797eeef0c5e1d89921e3f6010b440cab6d7f34fa2c2b694c3875a7b5cd29064"

        const val CLIENT_PLAINTEXT_0 = """{"type":"projects.ensure_repo","ephemeralCloneToken":"ghs_secret_123"}"""
        const val CLIENT_CT_0 =
            "GU_YCYGVRNHtI1U9he--FF92y3sDRxZgmOHbzhtMnddxBtPnoDq6bjfZv5WA4YHXqhuun57-BGMrIIxzVeNwnesuFIZuGWsy2-_QvF0q9d67k-66wZM"
        const val CLIENT_PLAINTEXT_1 = """{"id":"2","type":"ping","payload":{}}"""
        const val CLIENT_CT_1 = "E91OHzsQDZSDVbSgvboEDFuGx06GKdEsBb6ppm0IUNGzWQKuliENDAE0ZIZkJIBKQd4wyt0"

        const val HOST_PLAINTEXT_0 = """{"id":"1","ok":true}"""
        const val HOST_CT_0 = "t0vyacxCuDvXVf5iOa7cIIsDcSNbdSsyVDsvOAdJNCX_GLWv"
        /** A binary `/ws` frame of bytes 00 01 02 fd fe ff, as the host frames it. */
        const val HOST_PLAINTEXT_1 = "__bin__:AAEC_f7_"
        const val HOST_CT_1 = "Vx7LMBDm5x74eIA2CIVuMn_4RO33G8iRtzveDjTaTRE"

        const val DPOP_JTI = "nonce-1234"
        const val DPOP_IAT = 1_700_000_000_000L
        const val DPOP_CLAIMS =
            "eyJqdGkiOiJub25jZS0xMjM0IiwiaHRtIjoiUE9TVCIsImh0dSI6Ii92MS9ncmFudHMiLCJpYXQiOjE3MDAwMDAwMDAwMDAsInB1YmxpY1Nwa2kiOiJNRmt3RXdZSEtvWkl6ajBDQVFZSUtvWkl6ajBEQVFjRFFnQUVOY0pudGxtd1RwTUVuTVJkWlN5Rk0zQlRiamRtVjFMdFRtbUZsQ0ttTU4teFIzRVhJRjBHWUxjSS1ZQ2tMMHJvNDVXM0JacWhXZmVaT0oyejZiMXUxZyJ9"
        const val DPOP_SIGNATURE =
            "z6ff1GIhI0LZh6OZurOBm0BeE3J-j0c59lgA5S4Dd2M6j8AKQufjp2_8L6rggM3flRhZBOZetaQNTAeaKTzdww"

        fun wire(seq: Long, ct: String): String = """{"type":"e2ee_msg","seq":$seq,"ct":"$ct"}"""

        fun hello(): E2eeHello = E2eeHello(
            version = 1,
            hostId = HOST_ID,
            channelId = CHANNEL_ID,
            hostPublicSpki = HOST_SPKI,
            ephemeralSpki = HOST_EPHEMERAL_SPKI,
            signature = HELLO_SIGNATURE,
        )
    }

    /** A key pair from a fixed private scalar and its matching public SPKI. */
    fun keyPair(privateHex: String, publicSpki: String): KeyPair {
        val privateKey = KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(privateHex, 16), P256.params))
        return KeyPair(P256.parseSpki(publicSpki), privateKey)
    }

    fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
