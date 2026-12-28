package dev.usetroupe.android.drafts

import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** The composer a draft was typed in. [id] names it on disk. */
sealed interface DraftKey {
    val id: String

    /** The computer it belongs to, when the key says it. */
    val hostId: String? get() = null

    data class Chat(override val hostId: String, val chatId: String) : DraftKey {
        override val id get() = "$PREFIX$hostId/$chatId"

        companion object {
            const val PREFIX = "chat:"
        }
    }

    /** Home's composer with no project, on a computer. */
    data class HomeOn(override val hostId: String) : DraftKey {
        override val id get() = "$PREFIX$hostId"

        companion object {
            const val PREFIX = "home:"
        }
    }

    /** Home's composer with no project and before there is a computer. Older versions kept every computer's here. */
    data object Home : DraftKey {
        override val id get() = "home"
    }

    /** Home's composer set to a project. */
    data class Project(val projectId: String) : DraftKey {
        override val id get() = "$PREFIX$projectId"

        companion object {
            const val PREFIX = "project:"
        }
    }

    /**
     * A new chat of [projectId], or of none, that has no id of its own yet. It lives only as long as
     * the app does, so a draft of one from an earlier run is its project's ([target]).
     */
    data class Start(override val hostId: String, val startId: String, val projectId: String?) : DraftKey {
        override val id get() = "$PREFIX$hostId/$startId/${projectId.orEmpty()}"
        val target: DraftKey get() = of(projectId, hostId)

        companion object {
            const val PREFIX = "start:"
        }
    }

    /**
     * A message of the chat [chatId] from Send until its computer has it. [messageId] is its turn id for
     * life: the queue, a steer and the computer's history all name it so.
     */
    data class Sent(override val hostId: String, val chatId: String, val messageId: String) : DraftKey {
        override val id get() = "$PREFIX$hostId/$messageId/$chatId"

        companion object {
            const val PREFIX = "sent:"
        }
    }

    /** The order of a chat's waiting messages ([QueueNote]). */
    data class Queue(override val hostId: String, val chatId: String) : DraftKey {
        override val id get() = "$PREFIX$hostId/$chatId"

        companion object {
            const val PREFIX = "queue:"
        }
    }

    /** The commit message for the folder [root]. */
    data class Commit(override val hostId: String, val root: String) : DraftKey {
        override val id get() = "$PREFIX$hostId/$root"

        companion object {
            const val PREFIX = "commit:"
        }
    }

    companion object {
        /** Home's composer on [hostId], set to [projectId] or to none. */
        fun of(projectId: String?, hostId: String? = null): DraftKey = projectId?.let(::Project) ?: hostId?.let(::HomeOn) ?: Home

        fun parse(id: String): DraftKey? = when {
            id == Home.id -> Home
            id.startsWith(HomeOn.PREFIX) -> HomeOn(id.removePrefix(HomeOn.PREFIX))
            id.startsWith(Sent.PREFIX) -> id.removePrefix(Sent.PREFIX).split('/', limit = 3)
                .takeIf { it.size == 3 }?.let { (host, message, chat) -> Sent(host, chat, message) }
            id.startsWith(Queue.PREFIX) -> id.removePrefix(Queue.PREFIX).split('/', limit = 2)
                .takeIf { it.size == 2 }?.let { (host, chat) -> Queue(host, chat) }
            id.startsWith(Commit.PREFIX) -> id.removePrefix(Commit.PREFIX).split('/', limit = 2)
                .takeIf { it.size == 2 }?.let { (host, root) -> Commit(host, root) }
            id.startsWith(Start.PREFIX) -> id.removePrefix(Start.PREFIX).split('/', limit = 3)
                .takeIf { it.size == 3 }?.let { (host, start, project) -> Start(host, start, project.ifEmpty { null }) }
            id.startsWith(Project.PREFIX) -> Project(id.removePrefix(Project.PREFIX))
            id.startsWith(Chat.PREFIX) -> id.removePrefix(Chat.PREFIX).split('/', limit = 2)
                .takeIf { it.size == 2 }?.let { (host, chat) -> Chat(host, chat) }
            else -> null
        }
    }
}

/** Where typed and unsent messages are kept while the app is closed. */
interface DraftStore {
    suspend fun read(key: DraftKey): ComposerDraft?

    /** [host] is the computer the draft was typed for; it goes when that one is removed. */
    suspend fun write(key: DraftKey, draft: ComposerDraft, host: String? = key.hostId)

    suspend fun delete(key: DraftKey)

    /** Every draft there is with the computer it was typed for, after the old ones went, the oldest first. */
    suspend fun hosts(): Map<DraftKey, String?>

    /** When [key] was written, null when it is not there. */
    suspend fun savedAt(key: DraftKey): Long?
}

/**
 * One folder in [dir] per draft: `draft.json` and a file for the content of each picked file. The
 * content is a copy: Android lets the app read what the user picked only until it is closed. A copy
 * that is gone or cannot be read drops that file from the draft and keeps the rest.
 */
class FileDraftStore(
    private val dir: File,
    private val clock: () -> Long = System::currentTimeMillis,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : DraftStore {
    override suspend fun read(key: DraftKey): ComposerDraft? = withContext(io) {
        val folder = folder(key)
        val stored = stored(folder)
        val draft = stored?.let { draftOf(it, folder) }?.takeUnless { it.isBlank }
        if (draft == null) folder.deleteRecursively()
        draft
    }

    override suspend fun write(key: DraftKey, draft: ComposerDraft, host: String?) = withContext(io) {
        val folder = folder(key)
        if (!folder.isDirectory && !folder.mkdirs()) throw IOException("No folder for a draft")
        val names = draft.attachments.map { attachment ->
            hash(attachment.id).also { name -> File(folder, name).let { if (!it.exists()) replace(it, content(attachment)) } }
        }
        replace(File(folder, DRAFT), json(key, draft, names, host).toString())
        val kept = names.toSet() + DRAFT
        folder.listFiles().orEmpty().forEach { if (it.name !in kept) it.delete() }
    }

    override suspend fun delete(key: DraftKey) {
        withContext(io) { folder(key).deleteRecursively() }
    }

    override suspend fun hosts(): Map<DraftKey, String?> = withContext(io) {
        dir.listFiles().orEmpty().mapNotNull { folder ->
            val json = stored(folder)
            val key = json?.string("key")?.let { DraftKey.parse(it) }
            if (key == null) folder.deleteRecursively()
            key?.let { Triple(json["savedAt"]?.jsonPrimitive?.longOrNull ?: 0L, it, json.string("host")) }
        }.sortedBy { it.first }.associate { (_, key, host) -> key to host }
    }

    override suspend fun savedAt(key: DraftKey): Long? = withContext(io) { stored(folder(key))?.get("savedAt")?.jsonPrimitive?.longOrNull }

    /** What `draft.json` says; null when there is none, it is damaged, or it is too old. */
    private fun stored(folder: File): JsonObject? {
        val file = File(folder, DRAFT)
        if (!file.isFile) return null
        val json = runCatching { TroupeJson.parseToJsonElement(file.readText()).jsonObject }.getOrNull() ?: return null
        val savedAt = json["savedAt"]?.jsonPrimitive?.longOrNull ?: return null
        return json.takeIf { clock() - savedAt < MAX_AGE_MS }
    }

    private fun json(key: DraftKey, draft: ComposerDraft, names: List<String>, host: String?): JsonObject = buildJsonObject {
        put("key", key.id)
        put("host", host)
        put("savedAt", clock())
        put("text", draft.displayText())
        put("selectionStart", draft.selectionStart)
        put("selectionEnd", draft.selectionEnd)
        put("meant", draft.meant)
        put("skills", JsonObject(draft.skillPaths.mapValues { JsonPrimitive(it.value) }))
        put(
            "files",
            buildJsonArray {
                draft.attachments.forEachIndexed { index, attachment ->
                    add(
                        buildJsonObject {
                            put("id", attachment.id)
                            put("name", attachment.name)
                            put("type", attachment.mimeType)
                            put("kind", kind(attachment))
                            put("content", names[index])
                        },
                    )
                }
            },
        )
    }

    private fun draftOf(json: JsonObject, folder: File): ComposerDraft {
        val draft = ComposerDraft.fromDisplay(json.string("text").orEmpty())
        val end = draft.text.length
        return draft.copy(
            selectionStart = json["selectionStart"]?.jsonPrimitive?.intOrNull?.coerceIn(0, end) ?: end,
            selectionEnd = json["selectionEnd"]?.jsonPrimitive?.intOrNull?.coerceIn(0, end) ?: end,
            meant = json["meant"]?.jsonPrimitive?.booleanOrNull == true,
            skillPaths = (json["skills"] as? JsonObject).orEmpty().mapValues { it.value.jsonPrimitive.content },
            attachments = (json["files"] as? JsonArray).orEmpty().mapNotNull { attachment(it as? JsonObject ?: return@mapNotNull null, folder) },
        )
    }

    private fun attachment(json: JsonObject, folder: File): PendingAttachment? {
        val id = json.string("id") ?: return null
        val name = json.string("name") ?: return null
        val type = json.string("type") ?: return null
        val file = json.string("content")?.let { File(folder, it) } ?: return null
        val content = runCatching { file.readText() }.getOrNull() ?: return null
        return when (json.string("kind")) {
            IMAGE -> PendingAttachment.Image(id, name, type, content)
            TEXT -> PendingAttachment.TextFile(id, name, type, content)
            KEPT -> runCatching { TroupeJson.decodeFromString(ContentBlock.serializer(), content) }.getOrNull()
                ?.let { PendingAttachment.Kept(id, name, type, it) }
            else -> null
        }
    }

    private fun kind(attachment: PendingAttachment): String = when (attachment) {
        is PendingAttachment.Image -> IMAGE
        is PendingAttachment.TextFile -> TEXT
        is PendingAttachment.Kept -> KEPT
    }

    private fun content(attachment: PendingAttachment): String = when (attachment) {
        is PendingAttachment.Image -> attachment.data
        is PendingAttachment.TextFile -> attachment.text
        is PendingAttachment.Kept -> TroupeJson.encodeToString(ContentBlock.serializer(), attachment.block)
    }

    private fun JsonObject.string(name: String): String? = (this[name] as? JsonPrimitive)?.contentOrNull

    /** The app can be killed at any moment, so a file is either the old one or the whole new one. */
    private fun replace(file: File, text: String) {
        val part = File(file.parentFile, file.name + ".part")
        part.writeText(text)
        if (!part.renameTo(file)) throw IOException("A draft file could not be replaced")
    }

    private fun folder(key: DraftKey) = File(dir, hash(key.id))

    private fun hash(text: String): String =
        MessageDigest.getInstance("SHA-256").digest(text.encodeToByteArray()).joinToString("") { "%02x".format(it) }

    companion object {
        const val MAX_AGE_MS = 30L * 24 * 60 * 60 * 1000

        private const val DRAFT = "draft.json"
        private const val IMAGE = "image"
        private const val TEXT = "text"
        private const val KEPT = "kept"
    }
}
