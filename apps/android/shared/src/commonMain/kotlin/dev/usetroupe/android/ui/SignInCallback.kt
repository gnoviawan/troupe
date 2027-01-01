package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.platform.urlDecode

/** Hears the browser come back from a sign-in that ends at an address of this device. */
fun interface SignInCallback {
    /**
     * Listens at [redirectUri] and then calls [listening]: open the browser there. Gives the whole
     * address the browser came to with the [state] of this sign-in; null when it could not listen
     * or nobody came.
     *
     * @throws okio.IOException when it stopped hearing while the browser was open
     */
    suspend fun receive(redirectUri: String, state: String, listening: () -> Unit): String?
}

/** The value of [name] in a query string, decoded. */
fun queryOf(query: String, name: String): String? = query.split('&')
    .firstOrNull { it.substringBefore('=') == name }
    ?.let { runCatching { urlDecode(it.substringAfter('=', "")) }.getOrNull() }
