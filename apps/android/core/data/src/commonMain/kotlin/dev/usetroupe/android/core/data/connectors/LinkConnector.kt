package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.model.ConnectorValue
import dev.usetroupe.android.core.model.InstallReview
import dev.usetroupe.android.core.model.InstallReviewValue

/** What came of a typed field: the value to save, or what is wrong with it in words. */
sealed interface Typed<out T> {
    data class Ok<T>(val value: T) : Typed<T> {
        // It can be a key.
        override fun toString(): String = "Ok"
    }

    data class Wrong(val words: String) : Typed<Nothing>
}

private const val NO_ADDRESS = "That is not a web address. It looks like https://mcp.example.com."
private const val ODD_SIGN =
    "An address has only plain letters, and no space or backslash. A name in other letters has a form that starts with xn--."
private const val AUTHORIZATION = "Authorization"
private val SCHEME = Regex("^[a-z][a-z0-9+.-]*://", RegexOption.IGNORE_CASE)

/** A connector's web address as somebody typed it; `https://` may be left out. */
fun webAddress(typed: String): Typed<String> {
    val text = typed.trim()
    if (text.isEmpty()) return Typed.Wrong("Fill in the address.")
    if (text.any { it <= ' ' || it > '~' || it == '\\' }) return Typed.Wrong(ODD_SIGN)
    val url = if (SCHEME.containsMatchIn(text)) text else "https://$text"
    if ('@' in WebHost.authority(url).orEmpty()) return Typed.Wrong("Take the name and password out of the address. A key has its own field.")
    val host = WebHost.of(url) ?: return Typed.Wrong(NO_ADDRESS)
    // One word is a name or a typo; a computer on the own network is written with http:// or a port.
    if (url != text && host.port == null && !host.isIp && !host.isLoopback && '.' !in host.name) return Typed.Wrong(NO_ADDRESS)
    return Typed.Ok(url.substringBefore('#'))
}

/** The `Authorization` a server gets for a typed key. A bare token is a bearer token; `Basic abc` goes as it is. */
fun authorization(typed: String): Typed<String?> {
    val key = typed.trim()
    if (key.isEmpty()) return Typed.Ok(null)
    if (key.any { it < ' ' || it > '~' }) return Typed.Wrong("The key has a sign that cannot be sent. Copy it again.")
    return Typed.Ok(if (' ' in key) key else "Bearer $key")
}

/** Whether [key] is `$NAME` or `${NAME}`. The computer sends a header as it is typed: it looks up no variable (`acp/mcp_probe.rs`). */
fun looksLikeVariable(key: String): Boolean = VARIABLE.containsMatchIn(key.trim())

private val VARIABLE = Regex("(^|\\s)\\$(\\w+|\\{\\w+\\})$")

/** What a link starts. The path says which of the two ways the server talks (`acp-mcp-persistence.ts` `transportForUrl`). */
fun linkTo(url: String, authorization: String?): ConnectorLaunch.Remote = ConnectorLaunch.Remote(
    url = url,
    headers = listOfNotNull(authorization?.let { ConnectorValue(AUTHORIZATION, it) }),
    sse = isSse(url),
)

/** What an edit does with the key that is saved. */
sealed interface KeyEdit {
    data object Keep : KeyEdit

    data object Remove : KeyEdit

    class Replace(val authorization: String) : KeyEdit
}

val ConnectorLaunch.Remote.hasKey: Boolean get() = headers.any { it.isKey }

/** The names of the other headers it sends. */
val ConnectorLaunch.Remote.otherHeaders: List<String> get() = headers.filterNot { it.isKey }.map { it.name }

private val ConnectorValue.isKey: Boolean get() = name.equals(AUTHORIZATION, ignoreCase = true)

/** This server at [url] with what [key] says; its other headers stay. An address that did not change keeps the way it talks. */
fun ConnectorLaunch.Remote.changed(url: String, key: KeyEdit): ConnectorLaunch.Remote = copy(
    url = url,
    headers = when (key) {
        KeyEdit.Keep -> headers
        KeyEdit.Remove -> headers.filterNot { it.isKey }
        is KeyEdit.Replace -> headers.filterNot { it.isKey } + ConnectorValue(AUTHORIZATION, key.authorization)
    },
    sse = if (url == this.url) sse else isSse(url),
)

/** The same review an install from the catalog gets. */
fun ConnectorLaunch.Remote.review(): InstallReview = InstallReview(
    transport = transport.wire,
    url = url,
    headers = headers.map { InstallReviewValue(it.name, isSecret = true, origin = "user") },
    warnings = listOfNotNull("sends-data-remote", "not-encrypted".takeIf { url.startsWith("http://", ignoreCase = true) && WebHost.of(url)?.isLoopback != true }),
)

/** A name for the server at [address], to offer: `mcp.linear.app` is Linear. Null while there is none to make. */
fun nameFor(address: String): String? {
    val url = (webAddress(address) as? Typed.Ok)?.value ?: return null
    val host = WebHost.of(url) ?: return null
    if (host.isIp) return host.name.takeUnless { it.startsWith("[") }
    val labels = host.name.removeSuffix(".").split('.')
    // Whose server it is stands right before the ending: `linear.app.example.com` is Example.
    val shared = labels.size > 2 && labels.last().length == 2 && labels[labels.lastIndex - 1] in SHARED_ENDINGS
    val own = labels.dropLast(if (shared) 2 else 1).lastOrNull() ?: labels.first()
    return own.replaceFirstChar { it.uppercase() }
}

/** `co.uk`, `com.br`: endings of two parts. */
private val SHARED_ENDINGS = setOf("co", "com")

private fun isSse(url: String): Boolean = url.substringBefore('?').trimEnd('/').endsWith("/sse")
