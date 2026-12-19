package dev.usetroupe.android.feature.chat.transcript.markdown

// K0 spike: a copy of apps/android/feature/chat/.../markdown/FilePaths.kt whose only change is
// `percentDecode` in common Kotlin (digitToIntOrNull, decodeToString) instead of java.nio.

/**
 * Port of the PWA's path detection: `findFilePathMatches` (`lib/file-path-links.ts`) for bare
 * paths in prose, and `localLinkPath` (`components/chat/chat-markdown-file-links.ts`) for link
 * destinations.
 */
internal object FilePaths {
    class Match(val text: String, val start: Int)

    private val LINK = Regex(
        """(?:\.{1,2}[\\/]|[A-Za-z]:[\\/]|\\\\|/)?(?:[^\s\\/:*?"<>|`]+[\\/])+[^\s\\/:*?"<>|`]+(?:\.[A-Za-z0-9_-]+)?(?::\d+(?::\d+)?)?""",
    )
    private val URI_SCHEME_SLASHES = Regex("^[a-zA-Z][a-zA-Z0-9+.-]*://")
    private val URI_SCHEME = Regex("^[a-zA-Z][a-zA-Z0-9+.-]*:")
    private val PATH_PREFIX = Regex("^(?:\\.{1,2}/|~/|[A-Za-z]:/|/)")
    private val DOT_DIRECTORY = Regex("^\\.[A-Za-z]")
    private val DRIVE_START = Regex("^[A-Za-z]:")
    private val LINE_POSITION = Regex(
        "(?::(\\d+)(?::(\\d+))?|#L(\\d+)(?:C(\\d+))?(?:-L?\\d+(?:C\\d+)?)?)$",
        RegexOption.IGNORE_CASE,
    )
    private val FILE_EXTENSION = Regex("\\.[^.]+$")
    private val TRAILING_PUNCTUATION = Regex("[.,;!?]+$")
    private val TOKEN_TAIL = Regex("\\S+$")
    private val WRAPPER_PREFIX = Regex("^[`\"'(\\[{]+")
    private val WINDOWS_DRIVE = Regex("^[A-Za-z]:[\\\\/]")
    private val LINE_FRAGMENT = Regex("^L(\\d+)(?:C\\d+)?(?:-L?\\d+(?:C\\d+)?)?$", RegexOption.IGNORE_CASE)
    private val PATH_LINE = Regex("^[^:/\\\\]*\\.[^:/\\\\.]+:\\d+(?::\\d+)?$")
    private val UNC_PREFIX = Regex("^[\\\\/]{2}")
    private val LINE_SUFFIX = Regex(":(\\d+)(?::\\d+)?$")
    private val SLASH_DRIVE = Regex("^/[A-Za-z]:")

    private val WRAPPERS: List<Pair<Char, Char>> = listOf(
        '`' to '`',
        '"' to '"',
        '\'' to '\'',
        '(' to ')',
        '[' to ']',
    )

    fun find(line: String): List<Match> {
        if (!line.contains('/') && !line.contains('\\') && !line.contains(':')) return emptyList()
        val out = ArrayList<Match>()
        for (m in LINK.findAll(line)) {
            var text = trimTrailing(m.value)
            var start = m.range.first
            val wrapper = WRAPPERS.firstOrNull { (open, close) ->
                text.isNotEmpty() && text[0] == open && start + text.length < line.length && line[start + text.length] == close
            }
            if (wrapper != null) {
                text = text.substring(1)
                start += 1
            }
            if (text.isEmpty() || !looksLikeFilePath(text) || !hasPathEvidence(text) || isUrlAdjacent(line, start, text)) {
                continue
            }
            out.add(Match(text, start))
        }
        return out
    }

    private fun looksLikeFilePath(text: String): Boolean {
        if (URI_SCHEME_SLASHES.containsMatchIn(text)) return false
        return text.contains('/') || text.contains('\\') || DRIVE_START.containsMatchIn(text)
    }

    fun hasPathEvidence(text: String): Boolean {
        val normalized = text.replace('\\', '/')
        if (PATH_PREFIX.containsMatchIn(normalized)) return true
        val position = LINE_POSITION.find(normalized)
        if (position != null && position.groups[1] != null) return true
        val segments = stripLinePosition(normalized).split('/').filter { it.isNotEmpty() }
        val last = segments.lastOrNull() ?: ""
        val extension = FILE_EXTENSION.find(last)?.value
        if (extension != null && extension.any { it.isLetter() }) return true
        val first = segments.firstOrNull() ?: ""
        if (DOT_DIRECTORY.containsMatchIn(first)) return true
        return segments.size >= 3 && segments.any { seg -> seg.any { it in 'a'..'z' || it in 'A'..'Z' } }
    }

    private fun trimTrailing(value: String): String {
        var result = TRAILING_PUNCTUATION.replace(value, "")
        for ((open, close) in WRAPPERS) {
            while (result.isNotEmpty() && result[result.length - 1] == close && !result.contains(open)) {
                result = result.substring(0, result.length - 1)
            }
        }
        return result
    }

    private fun isUrlAdjacent(line: String, start: Int, text: String): Boolean {
        val before = line.substring(0, start)
        val tokenStart = TOKEN_TAIL.find(before)?.range?.first ?: return false
        val end = start + if (text.startsWith("/")) 1 else 0
        val tokenPrefix = WRAPPER_PREFIX.replace(line.substring(tokenStart, end), "")
        return URI_SCHEME_SLASHES.containsMatchIn(tokenPrefix)
    }

    fun stripLinePosition(value: String): String = LINE_POSITION.replace(value, "")

    /** The line number of a `:42`, `:42:7` or `#L42` suffix, or null. */
    fun lineOf(value: String): Int? {
        val m = LINE_POSITION.find(value) ?: return null
        val raw = m.groups[1]?.value ?: m.groups[3]?.value ?: return null
        val line = raw.toIntOrNull() ?: return null
        return if (line > 0) line else null
    }

    /** A bare path match as (path, line). */
    fun splitBare(text: String): Pair<String, Int?> = Pair(stripLinePosition(text), lineOf(text))

    /** A `localLinkPath` result `path[:line]` as (path, line). */
    fun splitLinkPath(path: String): Pair<String, Int?> {
        val m = LINE_SUFFIX.find(path) ?: return Pair(path, null)
        val line = m.groupValues[1].toIntOrNull()
        return Pair(path.substring(0, m.range.first), if (line != null && line > 0) line else null)
    }

    /**
     * The local path a link destination points at (a `#L<n>` fragment becomes a `:<n>` suffix), or
     * null when the link must stay a normal link.
     */
    fun localLinkPath(url: String): String? {
        val trimmed = url.trim()
        if (trimmed.isEmpty() || trimmed.startsWith("#")) return null
        val hashIndex = trimmed.indexOf('#')
        val beforeFragment = if (hashIndex < 0) trimmed else trimmed.substring(0, hashIndex)
        val fragment = if (hashIndex < 0) "" else trimmed.substring(hashIndex + 1)
        val queryIndex = beforeFragment.indexOf('?')
        val target = if (queryIndex < 0) beforeFragment else beforeFragment.substring(0, queryIndex)

        val path: String?
        if (target.startsWith("file:", ignoreCase = true)) {
            path = fileUrlPath(target.substring(5))
        } else {
            path = percentDecode(target)
            if (path != null) {
                if (UNC_PREFIX.containsMatchIn(path)) return null
                if (!WINDOWS_DRIVE.containsMatchIn(path) && !PATH_LINE.containsMatchIn(path) && URI_SCHEME.containsMatchIn(path)) {
                    return null
                }
            }
        }
        if (path.isNullOrEmpty() || path.any { it.code < 0x20 || it.code == 0x7f }) return null
        val line = LINE_FRAGMENT.find(fragment)
        return if (line != null && !LINE_SUFFIX.containsMatchIn(path)) "$path:${line.groupValues[1]}" else path
    }

    private fun fileUrlPath(rest0: String): String? {
        var rest = rest0
        if (rest.startsWith("//")) {
            val slash = rest.indexOf('/', 2)
            val authority = if (slash < 0) rest.substring(2) else rest.substring(2, slash)
            if (authority.isNotEmpty() && !authority.equals("localhost", ignoreCase = true)) return null
            rest = if (slash < 0) "" else rest.substring(slash)
        }
        val decoded = percentDecode(rest) ?: return null
        if (!decoded.startsWith("/") || decoded == "/") return null
        if (UNC_PREFIX.containsMatchIn(decoded)) return null
        return if (SLASH_DRIVE.containsMatchIn(decoded)) decoded.substring(1) else decoded
    }

    /** `decodeURIComponent`: `%XX` runs decode as UTF-8; a malformed escape gives null. */
    fun percentDecode(value: String): String? {
        if (!value.contains('%')) return value
        val sb = StringBuilder()
        var i = 0
        while (i < value.length) {
            val c = value[i]
            if (c != '%') {
                sb.append(c)
                i++
                continue
            }
            val bytes = ArrayList<Byte>()
            while (i < value.length && value[i] == '%') {
                if (i + 2 >= value.length) return null
                val hi = value[i + 1].digitToIntOrNull(16) ?: return null
                val lo = value[i + 2].digitToIntOrNull(16) ?: return null
                bytes.add((hi * 16 + lo).toByte())
                i += 3
            }
            try {
                sb.append(bytes.toByteArray().decodeToString(throwOnInvalidSequence = true))
            } catch (e: CharacterCodingException) {
                return null
            }
        }
        return sb.toString()
    }
}
