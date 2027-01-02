package dev.usetroupe.android.feature.chat.transcript.media

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf

/** The computer and the folder a chat works in: where a path its agent writes leads. */
@Immutable
data class MediaPlace(val hostId: String, val folder: String?)

/** Null where no computer stands behind the words, and then only `https:` and `data:` pictures can show. */
val LocalMediaPlace = compositionLocalOf<MediaPlace?> { null }

/** The agent still works, so a picture it named can still be written or change. */
val LocalAgentWorks = compositionLocalOf { false }

/**
 * A picture or video on the disk of a computer. [address] stands for it wherever a media url does.
 * Only [mediaAddress] makes one: an agent that writes the scheme itself gets nothing, so a reply
 * cannot name another computer than its own.
 */
@Immutable
data class ComputerFile(val hostId: String, val path: String) {
    val address: String get() = "$SCHEME${hostId.length}:$hostId$path"
    val name: String get() = path.substringAfterLast('/')

    companion object {
        private const val SCHEME = "troupe-file:"

        fun of(address: String): ComputerFile? {
            if (!address.startsWith(SCHEME)) return null
            val rest = address.substring(SCHEME.length)
            val length = rest.substringBefore(':').toIntOrNull() ?: return null
            val named = rest.substringAfter(':')
            return if (length in 0..named.length) ComputerFile(named.substring(0, length), named.substring(length)) else null
        }
    }
}

private val UrlScheme = Regex("^[a-zA-Z][a-zA-Z0-9+.-]*:")
private val WindowsDrive = Regex("^[A-Za-z]:[\\\\/]")

/** Server and share, or a Linux inside Windows: `\\wsl.localhost\Ubuntu`. */
private val Share = Regex("^[\\\\/]{2}[^\\\\/]+[\\\\/][^\\\\/]+")

/**
 * What a loader opens for [written], the destination an agent gave: `https:` and `data:` as they
 * are, a path as the [ComputerFile] it names on the chat's computer, and "" for one that leads
 * nowhere.
 */
fun mediaAddress(written: String, place: MediaPlace?): String {
    val url = written.trim()
    if (url.startsWith("https://", ignoreCase = true) || url.startsWith("data:", ignoreCase = true)) return url
    if (place == null) return ""
    // The computer sends no sound file, and a player row that can only fail says less than the name.
    val path = localMediaPath(url, place.folder)?.takeIf { replyMediaKind(it) != ReplyMediaKind.Audio } ?: return ""
    return ComputerFile(place.hostId, path).address
}

/**
 * `resolveLocalImagePath` (`chat-markdown-images.ts`): the absolute path of a `file:` address, an
 * absolute path or one relative to [folder], without `.` and `..`, which the computer refuses. Null
 * for another machine's share, another scheme, and a relative path without a folder. Where the
 * desktop gives up on a `%` that escapes nothing, it stays a percent sign here.
 */
internal fun localMediaPath(url: String, folder: String?): String? {
    if (url.isEmpty()) return null
    if (url.startsWith("file://", ignoreCase = true)) {
        val path = decoded(url.substring("file://".length))
        // `file://C:/a.png`, a slash short.
        if (WindowsDrive.containsMatchIn(path)) return canonicalPath(path)
        if (!path.startsWith("/")) return null
        return canonicalPath(if (WindowsDrive.containsMatchIn(path.drop(1))) path.drop(1) else path)
    }
    val path = decoded(url)
    return when {
        path.startsWith("//") || path.startsWith("\\\\") -> null
        WindowsDrive.containsMatchIn(path) -> canonicalPath(path)
        UrlScheme.containsMatchIn(path) -> null
        path.startsWith("/") || path.startsWith("\\") -> canonicalPath(path)
        folder.isNullOrBlank() -> null
        // The chat works there, so the computer reaches it. What an agent names itself never starts so.
        else -> canonicalPath("${folder.trimEnd('/', '\\')}/$path", Share.find(folder)?.value)
    }
}

/** [url] without its escapes, except an escaped slash as on the desktop, and without a `?v=2` or `#top` after a picture's name. */
private fun decoded(url: String): String {
    val bare = if (hasMediaExtension(url)) url else url.substringBefore('#').substringBefore('?').takeIf(::hasMediaExtension) ?: url
    if ('%' !in bare) return bare
    val out = java.io.ByteArrayOutputStream(bare.length)
    var i = 0
    while (i < bare.length) {
        val code = if (bare[i] == '%' && i + 2 < bare.length) bare.substring(i + 1, i + 3).takeIf { it.all(::isHex) }?.toInt(16) else null
        if (code != null && code != '/'.code) {
            out.write(code)
            i += 3
        } else {
            val end = if (bare[i].isHighSurrogate() && i + 1 < bare.length) i + 2 else i + 1
            out.write(bare.substring(i, end).toByteArray())
            i = end
        }
    }
    return out.toString("UTF-8")
}

private fun isHex(c: Char): Boolean = c in '0'..'9' || c in 'a'..'f' || c in 'A'..'F'

/** [share] is the start of [path] that no `..` leaves. */
private fun canonicalPath(path: String, share: String? = null): String {
    val slashed = path.replace('\\', '/')
    val root = when {
        share != null -> slashed.take(share.length) + "/"
        WindowsDrive.containsMatchIn(slashed) -> slashed.take(3)
        else -> "/"
    }
    val parts = ArrayList<String>()
    for (part in slashed.substring(root.length.coerceAtMost(slashed.length)).split('/')) {
        when (part) {
            "", "." -> Unit
            ".." -> parts.removeLastOrNull()
            else -> parts.add(part)
        }
    }
    return root + parts.joinToString("/")
}
