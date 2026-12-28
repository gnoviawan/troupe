package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.CatalogItem
import dev.usetroupe.android.core.model.CatalogReason

private val RUNTIMES = mapOf("npx" to "Node.js (npx)", "uvx" to "uv (uvx)", "docker" to "Docker", "dotnet" to ".NET SDK 10 or newer")

/** Why [computer] cannot add this, in one line; null when it can. */
fun CatalogItem.cannot(computer: String): String? = when {
    state == "installable" && defaultOption != null -> null
    else -> (reason ?: CatalogReason("no-install-options")).words(computer)
}

/** `mcp-catalog-copy.ts` `mcpCatalogReasonText`, shorter for a phone. A code this app does not know still has an answer. */
fun CatalogReason.words(computer: String): String = when (code) {
    "needs-runtime" -> "Install ${RUNTIMES[runtime] ?: runtime ?: "its runtime"} on $computer first."
    "no-install-options" -> "The catalog has only its source code."
    "unparseable" -> "Its entry in the catalog cannot be read."
    "insecure-url" -> "Its address has no https."
    "local-network-url" -> "Its address is on a private network."
    "invalid-url" -> "Its web address is not right."
    "secret-in-url" -> "It wants a secret in its address. Troupe does not save one there."
    "secret-in-arguments" -> "It wants a secret in its command. Troupe does not save one there."
    "denied-env", "invalid-env-name" -> "It sets ${name ?: "a variable"}, which Troupe does not allow."
    "unpinned-version" -> "It names no fixed version."
    "unsupported-registry-type" -> "Troupe cannot install from ${registryType ?: "its source"}."
    "unsupported-registry" -> "Troupe does not download from ${registry ?: "its source"}."
    "unknown-remote-transport", "non-stdio-transport" -> "It talks in a way Troupe does not support (${transport ?: "unknown"})."
    "runtime-arguments", "runtime-hint-mismatch", "unsupported-launch-argument", "unsupported-runner", "invalid-command", "cmd-metacharacter" ->
        "It wants to start in a way Troupe does not allow."
    else -> "Troupe cannot install it."
}

/** What to say when an install stopped. */
fun InstallFailure.words(computer: String): String = when (this) {
    is InstallFailure.Unsupported -> reason.words(computer)
    is InstallFailure.Save -> "$computer approved it, but it is not in the list. Try again."
    is InstallFailure.Host -> when (code) {
        InstallCodes.NOT_LISTED -> "The catalog no longer has this version."
        InstallCodes.PLAN_EXPIRED, InstallCodes.PLAN_NOT_FOUND, InstallCodes.PLAN_CONSUMED, InstallCodes.PLAN_WRONG_CALLER, InstallCodes.PLAN_MISMATCH ->
            "The review is too old. Read it again."
        else -> "$computer did not add it. Try again."
    }
}
