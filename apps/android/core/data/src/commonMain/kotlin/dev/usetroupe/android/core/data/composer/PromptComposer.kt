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

    /** Part of a message that came back for an edit and that the phone has no picker for: it goes out again as it was. */
    data class Kept(override val id: String, override val name: String, override val mimeType: String, val block: ContentBlock) : PendingAttachment
}

/** A project file or folder, as the `@` menu lists it: [path] is relative to the project root. */
data class FileMention(val path: String, val absPath: String) {
    /** A folder (`isFolderTokenPath`): the send writes its bare path and links nothing. */
    val isFolder: Boolean get() = absPath.endsWith("/")

    /** The pill a pick writes: a file by its name, a folder by its path (`use-composer-mentions.ts` `select`). */
    val token: PromptToken.File get() = PromptToken.File(if (isFolder) path else path.substringAfterLast('/'), absPath)
}

/** A skill a send cites: the agent reads its body from [path] (`lib/skills-prompt.ts` `FramedSkill`). */
data class SkillRef(val name: String, val path: String)

/**
 * What one send carries. [text] is the user's own words in display form (pill tokens included), and
 * when the prompt is more than plain text, [blocks] is what goes out.
 */
data class OutgoingPrompt(val text: String, val blocks: PromptBlocks? = null) {
    /** The bubble the host's echo will make, read the same way, so a screen can show it before that. */
    val bubble: DisplayPrompt
        get() = wireBlocksToDisplay(blocks?.let { it.display ?: it.wire } ?: listOf(ContentBlock.Text(text)))
}

/** What [composePrompt] and [resendPrompt] made of a draft. */
sealed interface ComposeResult {
    /** Nothing to send. */
    data object Empty : ComposeResult

    /** No path is known for this skill, so the agent could not read it. The draft stays. */
    data class MissingSkill(val name: String) : ComposeResult {
        /** The PWA's own words (`use-chat-composer.ts` `buildPromptParts`). */
        val message: String get() = "Skill '$name' is missing a path"
    }

    data class Ready(val prompt: OutgoingPrompt) : ComposeResult
}

/**
 * The prompt a draft sends: `buildPromptParts` (`components/chat/use-chat-composer.ts:381-435`)
 * followed by `buildComposerSend` (`components/chat/composer-send-blocks.ts:29-93`). [display] is the
 * draft in display form, its pills as sentinel tokens. `ComposerVectorsTest` holds the two clients to
 * the same bytes.
 */
fun composePrompt(display: String, attachments: List<PendingAttachment> = emptyList(), skillPaths: Map<String, String> = emptyMap()): ComposeResult {
    val tokens = promptTokens(display)
    val skills = resolveSkills(tokens, skillPaths) { return ComposeResult.MissingSkill(it) }
    val wireText = composerWireText(display, skills)
    val files = fileBlocks(tokens)
    if (wireText.isEmpty() && attachments.isEmpty() && files.isEmpty()) return ComposeResult.Empty
    val trimmed = display.jsTrim()
    // A folder rides as text only, so on its own it is a plain prompt in both clients.
    val pills = tokens.filterNot { it is PromptToken.File && it.isFolder }
    val blocks = when {
        attachments.isNotEmpty() -> {
            val added = attachments.map(::attachmentBlock)
            PromptBlocks(
                wire = dedupeLinks(textBlock(wireText) + added + files),
                display = if (pills.isNotEmpty()) dedupeLinks(textBlock(display) + added) else null,
            )
        }
        pills.isEmpty() -> null
        // `buildComposerSend` trims the display only when every pill is a command, a quote or a tool.
        pills.all { it is PromptToken.Command || it is PromptToken.Context || it is PromptToken.Tool } ->
            PromptBlocks(textBlock(wireText), textBlock(trimmed))
        else -> PromptBlocks(dedupeLinks(textBlock(wireText) + files), textBlock(display))
    }
    return ComposeResult.Ready(OutgoingPrompt(if (blocks == null) wireText else trimmed, blocks))
}

/**
 * A sent prompt again, from the blocks its bubble shows (`retryWireBlocks`,
 * `lib/composer/retry-wire.ts:102-121`). The display goes back unchanged, so the new bubble keeps
 * its pills and attachments.
 */
fun resendPrompt(display: List<ContentBlock>, skillPaths: Map<String, String>): ComposeResult {
    val text = display.promptText()
    val tokens = promptTokens(text)
    val skills = resolveSkills(tokens, skillPaths) { return ComposeResult.MissingSkill(it) }
    val wireText = composerWireText(text, skills)
    val wire = dedupeLinks(textBlock(wireText) + display.filterNot { it is ContentBlock.Text } + fileBlocks(tokens))
    if (wire.isEmpty()) return ComposeResult.Empty
    val plain = tokens.isEmpty() && display.all { it is ContentBlock.Text }
    return ComposeResult.Ready(if (plain) OutgoingPrompt(wireText) else OutgoingPrompt(text.jsTrim(), PromptBlocks(wire, display)))
}

private inline fun resolveSkills(tokens: List<PromptToken>, paths: Map<String, String>, missing: (String) -> Nothing): List<SkillRef> =
    tokens.filterIsInstance<PromptToken.Skill>().map { it.name }.distinct()
        .map { name -> SkillRef(name, paths[name]?.takeIf { it.isNotEmpty() } ?: missing(name)) }

/** `fileMentionBlocks`: one `resource_link` per file, by path. A folder links nothing. */
private fun fileBlocks(tokens: List<PromptToken>): List<ContentBlock> = tokens.filterIsInstance<PromptToken.File>()
    .filterNot { it.isFolder }
    .distinctBy { it.absPath }
    .map { ContentBlock.ResourceLink(uri = pathToFileUrl(it.absPath), name = it.display, mimeType = guessMimeType(it.display)) }

/** `formatPromptWithSkills`: `# Agent Skills`, one `name: path` line per skill, `---`, then the text. */
fun frameSkills(skills: List<SkillRef>, userText: String): String {
    val lines = skills.filter { it.name.isNotBlank() && it.path.isNotBlank() }.distinctBy { it.name }
        .map { "${it.name.jsTrim()}: ${it.path.jsTrim()}" }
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
    is PendingAttachment.Kept -> attachment.block
}

/** `dedupeAttachmentBlocks`: a second `resource_link` to the same uri is dropped. */
fun dedupeLinks(blocks: List<ContentBlock>): List<ContentBlock> {
    val seen = HashSet<String>()
    return blocks.filter { it !is ContentBlock.ResourceLink || seen.add(it.uri) }
}

private fun textBlock(text: String): List<ContentBlock> = if (text.jsTrim().isEmpty()) emptyList() else listOf(ContentBlock.Text(text))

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
