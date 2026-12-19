package dev.usetroupe.android.core.net.connect

import java.net.URI
import java.net.URISyntaxException

/** The hosted Troupe Connect control plane (`infra/connect/src/worker.ts`). */
const val DEFAULT_CONNECT_URL = "https://connect.usetroupe.dev"

/**
 * Normalizes a self-hosted or hosted Connect URL to its origin, as the React client does
 * (`src/renderer/lib/troupe-connect/client.ts:96-119`): https anywhere, http only on loopback
 * for local development. Any path, query or fragment is dropped.
 *
 * @throws IllegalArgumentException when the URL is not an allowed Connect origin.
 */
fun normalizeConnectBaseUrl(raw: String): String {
    val trimmed = raw.trim().trimEnd('/')
    require(trimmed.isNotEmpty()) { "Connect URL is blank" }
    val uri =
        try {
            URI(trimmed)
        } catch (e: URISyntaxException) {
            throw IllegalArgumentException("Connect URL is not a URL", e)
        }
    require(uri.userInfo == null) { "Connect URL must not carry credentials" }
    val scheme = uri.scheme?.lowercase()
    val host = uri.host?.lowercase() ?: throw IllegalArgumentException("Connect URL has no host")
    val loopback = host == "localhost" || host == "127.0.0.1" || host == "[::1]"
    require(scheme == "https" || (scheme == "http" && loopback)) {
        "Connect URL must use https; http is allowed only for loopback development"
    }
    val port = if (uri.port == -1) "" else ":${uri.port}"
    return "$scheme://$host$port"
}
