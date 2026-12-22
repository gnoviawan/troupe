package dev.usetroupe.android.core.data.composer

import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.model.ContentBlock
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * A photo or file the user added to the draft, already read into what a send carries
 * (`src/renderer/components/chat/chat-attachments.ts` `PendingAttachment`). The phone has no host
 * path for a picked file, so there is no `file-ref` kind here: a file is an image or embedded text.
 */
sealed interface PendingAttachment {
    val id: String
    val name: String
    val mimeType: String

    /** `kind: 'image'`: ACP `image` `{type, mimeType, data}` with base64 [data]. */
    data class Image(
        override val id: String,
        override val name: String,
        override val mimeType: String,
        val data: String,
    ) : PendingAttachment

    /**
     * `kind: 'file-embed'`: ACP embedded `resource`
     * `{type:"resource", resource:{uri:"attachment:///<name>", mimeType, text}}`.
     */
    data class TextFile(
        override val id: String,
        override val name: String,
        override val mimeType: String,
        val text: String,
    ) : PendingAttachment
}

/**
 * A project file picked from the `@` menu. The draft shows `@[display]`; a send turns each one
 * still in the text into `([display])` plus a `resource_link` to [absPath]
 * (`lib/skill-tokens.ts` `fileToken`, `lib/composer/retry-wire.ts` `fileMentionBlocks`).
 */
data class FileMention(val display: String, val absPath: String) {
    val token: String get() = "@$display"

    /** A folder (`isFolderTokenPath`): the send writes its bare path and links nothing. */
    val isFolder: Boolean get() = absPath.endsWith("/")
}

/**
 * An agent skill picked from the `/` menu (`GET /skills`, `AgentSkillSummary`). The draft shows
 * `/[name]`; a send frames the prompt with the skill's [path] (`lib/skills-prompt.ts`).
 */
data class SkillRef(val name: String, val path: String) {
    val token: String get() = "/$name"
}

/** What one send carries: the user's [text] and, when the draft holds more than text, its ACP blocks. */
data class OutgoingPrompt(val text: String, val blocks: PromptBlocks? = null) {
    /** The queue's Edit can put it back into the draft only when nothing but text would be lost. */
    val textOnly: Boolean get() = blocks == null
}

/** The draft parts a send reads. */
data class PromptDraft(
    val text: String,
    val attachments: List<PendingAttachment> = emptyList(),
    val mentions: List<FileMention> = emptyList(),
    val skills: List<SkillRef> = emptyList(),
)

/**
 * The prompt a draft sends, or null when there is nothing to send
 * (`components/chat/composer-send-blocks.ts` `buildComposerSend`):
 * - text alone goes as plain text;
 * - attachments add one block each after the text block; with no mention or skill the wire is
 *   also what the bubble shows, so no display copy goes;
 * - each mention whose `@display` is still in the text reads `(display)` on the wire and adds a
 *   `resource_link`, deduped by uri (`dedupeAttachmentBlocks`);
 * - skills frame the wire text (`formatPromptWithSkills`).
 * With a mention or a skill the display keeps the user's own text (`displayContent`,
 * `src-tauri/src/web/ws/prompts.rs`: it becomes the recorded `user_prompt`).
 */
fun composePrompt(draft: PromptDraft): OutgoingPrompt? {
    val display = draft.text.trim()
    val mentions = draft.mentions.filter { containsToken(draft.text, it.token) }.distinctBy { it.absPath }
    val skills = draft.skills.filter { containsToken(draft.text, it.token) }.distinctBy { it.name }
    val attachmentBlocks = draft.attachments.map(::attachmentBlock)
    if (mentions.isEmpty() && skills.isEmpty()) {
        if (attachmentBlocks.isEmpty()) return display.takeIf { it.isNotEmpty() }?.let { OutgoingPrompt(it) }
        return OutgoingPrompt(display, PromptBlocks(textBlock(display) + attachmentBlocks))
    }
    var inline = draft.text
    for (skill in skills) inline = replaceToken(inline, skill.token, "(${skill.name})")
    for (mention in mentions) inline = replaceToken(inline, mention.token, if (mention.isFolder) mention.display else "(${mention.display})")
    val wireText = frameSkills(skills, inline.trim())
    val wire = dedupeLinks(textBlock(wireText) + attachmentBlocks + mentions.filterNot { it.isFolder }.map(::mentionBlock))
    val shown = dedupeLinks(textBlock(display) + attachmentBlocks)
    return OutgoingPrompt(display, PromptBlocks(wire, shown))
}

/** `formatPromptWithSkills`: `# Agent Skills`, one `name: path` line per skill, `---`, then the text. */
fun frameSkills(skills: List<SkillRef>, userText: String): String {
    val lines = skills.filter { it.name.isNotBlank() && it.path.isNotBlank() }.distinctBy { it.name }
        .map { "${it.name.trim()}: ${it.path.trim()}" }
    if (lines.isEmpty()) return userText
    val section = "# Agent Skills\n\n${lines.joinToString("\n")}"
    return if (userText.isEmpty()) section else "$section\n\n---\n\n$userText"
}

/** `attachmentToBlock`. */
fun attachmentBlock(attachment: PendingAttachment): ContentBlock = when (attachment) {
    is PendingAttachment.Image -> ContentBlock.Image(data = attachment.data, mimeType = attachment.mimeType)
    is PendingAttachment.TextFile -> ContentBlock.Resource(
        resource = buildJsonObject {
            put("uri", "attachment:///${encodeUriComponent(attachment.name)}")
            put("mimeType", attachment.mimeType)
            put("text", attachment.text)
        },
    )
}

/** `attachmentToBlock` for a `file-ref`: `{type:"resource_link", uri:"file://…", name, mimeType}`. */
fun mentionBlock(mention: FileMention): ContentBlock =
    ContentBlock.ResourceLink(uri = pathToFileUrl(mention.absPath), name = mention.display, mimeType = guessMimeType(mention.display))

/** `dedupeAttachmentBlocks`: a second `resource_link` to the same uri is dropped. */
fun dedupeLinks(blocks: List<ContentBlock>): List<ContentBlock> {
    val seen = HashSet<String>()
    return blocks.filter { it !is ContentBlock.ResourceLink || seen.add(it.uri) }
}

private fun textBlock(text: String): List<ContentBlock> = if (text.isBlank()) emptyList() else listOf(ContentBlock.Text(text))

/**
 * True when [token] stands as its own word in [text]: at the start or after whitespace, and
 * before the end, whitespace or closing punctuation. `@src/a.ts` does not match `@src/a.tsx`.
 */
fun containsToken(text: String, token: String): Boolean = tokenStarts(text, token).any()

/** Every standalone [token] in [text] replaced by [with]. */
fun replaceToken(text: String, token: String, with: String): String {
    val starts = tokenStarts(text, token).toList()
    if (starts.isEmpty()) return text
    val out = StringBuilder()
    var last = 0
    for (start in starts) {
        out.append(text, last, start).append(with)
        last = start + token.length
    }
    return out.append(text, last, text.length).toString()
}

private fun tokenStarts(text: String, token: String): Sequence<Int> = sequence {
    if (token.isEmpty()) return@sequence
    var from = 0
    while (true) {
        val at = text.indexOf(token, from)
        if (at < 0) break
        val end = at + token.length
        val before = at == 0 || text[at - 1].isWhitespace()
        val after = end == text.length || text[end].isWhitespace() || text[end] in TOKEN_TRAILERS
        if (before && after) yield(at)
        from = at + 1
    }
}

private const val TOKEN_TRAILERS = ".,;:!?)"

/** The PWA's `MAX_IMAGE_BYTES`: a bigger image is refused. */
const val MAX_IMAGE_BYTES: Long = 10L * 1024 * 1024

/** The PWA's `MAX_EMBED_BYTES`: a bigger text file is refused. */
const val MAX_EMBED_BYTES: Long = 512L * 1024

/** `pathToFileUrl`: forward slashes, a leading `/`, and `encodeURI` escaping. */
fun pathToFileUrl(path: String): String {
    val norm = path.replace('\\', '/')
    val withSlash = if (norm.startsWith("/")) norm else "/$norm"
    return "file://" + percentEncode(withSlash, URI_KEEP)
}

/** `encodeURIComponent`. */
fun encodeUriComponent(value: String): String = percentEncode(value, COMPONENT_KEEP)

private const val COMPONENT_KEEP = "-_.!~*'()"
private const val URI_KEEP = "$COMPONENT_KEEP;,/?:@&=+$#"

private fun percentEncode(value: String, keep: String): String {
    val out = StringBuilder()
    for (byte in value.encodeToByteArray()) {
        val code = byte.toInt() and 0xFF
        val c = code.toChar()
        if (code < 0x80 && (c.isLetterOrDigit() || c in keep)) {
            out.append(c)
        } else {
            out.append('%').append(HEX[code shr 4]).append(HEX[code and 0xF])
        }
    }
    return out.toString()
}

private const val HEX = "0123456789ABCDEF"

/** `fileExtension`: the lower-cased extension of the last path segment, or "" when it has none. */
fun fileExtension(name: String): String {
    val base = name.substringAfterLast('/')
    val dot = base.lastIndexOf('.')
    if (dot <= 0 || dot == base.length - 1) return ""
    return base.substring(dot + 1).lowercase()
}

/** `guessMimeType`: the media type, else the text table, else `text/plain`. */
fun guessMimeType(name: String): String {
    val ext = fileExtension(name)
    return MEDIA_MIME[ext] ?: TEXT_MIME[ext] ?: "text/plain"
}

/** `isTextLike`: a text mime type, a known code or config extension, or a known plain-text basename. */
fun isTextLike(name: String, mimeType: String?): Boolean {
    if (mimeType != null && (mimeType.startsWith("text/") || mimeType in TEXT_APPLICATION_MIME)) return true
    val ext = fileExtension(name)
    if (ext.isEmpty()) return name.substringAfterLast('/').lowercase() in TEXT_BASENAMES
    return ext == "svg" || ext in TEXT_MIME
}

fun isImageMime(mimeType: String?): Boolean = mimeType?.startsWith("image/") == true

private val TEXT_APPLICATION_MIME = setOf(
    "application/json", "application/xml", "application/yaml", "application/toml", "application/sql", "application/graphql",
)

/** `media-kind.ts` image types, the ones an agent reads as an image. */
private val MEDIA_MIME = mapOf(
    "png" to "image/png",
    "jpg" to "image/jpeg",
    "jpeg" to "image/jpeg",
    "gif" to "image/gif",
    "webp" to "image/webp",
    "svg" to "image/svg+xml",
)

/** `chat-attachments.ts` `EXT_MIME`. */
private val TEXT_MIME = mapOf(
    "txt" to "text/plain", "md" to "text/markdown", "mdx" to "text/markdown", "csv" to "text/csv",
    "tsv" to "text/tab-separated-values", "log" to "text/plain", "rtf" to "text/rtf",
    "json" to "application/json", "jsonc" to "application/json", "yaml" to "application/yaml",
    "yml" to "application/yaml", "toml" to "application/toml", "xml" to "application/xml",
    "ini" to "text/plain", "env" to "text/plain", "cfg" to "text/plain", "conf" to "text/plain",
    "properties" to "text/plain", "html" to "text/html", "htm" to "text/html", "css" to "text/css",
    "scss" to "text/x-scss", "sass" to "text/x-sass", "less" to "text/x-less",
    "js" to "text/javascript", "cjs" to "text/javascript", "mjs" to "text/javascript", "jsx" to "text/jsx",
    "ts" to "text/typescript", "tsx" to "text/tsx", "py" to "text/x-python", "rb" to "text/x-ruby",
    "rs" to "text/x-rust", "go" to "text/x-go", "java" to "text/x-java", "kt" to "text/x-kotlin",
    "swift" to "text/x-swift", "c" to "text/x-c", "h" to "text/x-c", "cpp" to "text/x-c++",
    "cc" to "text/x-c++", "hpp" to "text/x-c++", "cs" to "text/x-csharp", "php" to "text/x-php",
    "sh" to "text/x-shellscript", "bash" to "text/x-shellscript", "zsh" to "text/x-shellscript",
    "ps1" to "text/x-powershell", "sql" to "application/sql", "graphql" to "application/graphql",
    "gql" to "application/graphql", "vue" to "text/plain", "svelte" to "text/plain", "astro" to "text/plain",
)

/** `TEXT_BASENAMES`: extensionless files that are still plain text. */
private val TEXT_BASENAMES = setOf(
    "dockerfile", "makefile", "rakefile", "gemfile", "procfile", "license", "readme", ".gitignore",
    ".gitattributes", ".env", ".npmrc", ".editorconfig", ".prettierrc", ".eslintrc", ".babelrc",
)
