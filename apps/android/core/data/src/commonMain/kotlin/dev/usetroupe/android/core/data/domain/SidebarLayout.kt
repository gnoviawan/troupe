package dev.usetroupe.android.core.data.domain

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull

/** What the shared layout says about one chat (`sidebar-layout.types.ts` `SidebarChatEntry`). */
@Serializable
data class ChatPlace(
    /** Set on a pinned chat: pinned chats list by this key, then by id. */
    val pinKey: String? = null,
    /** When the chat was archived, epoch millis. An archived chat keeps its pin and gets it back when it returns. */
    val archivedAt: Long? = null,
)

/**
 * The layout every device of a computer shares, as far as this app reads it: the pins and the
 * archive, by session id. The rest of the record (groups, folders, manual order) stays in the
 * stored JSON and is written back as it was.
 */
@Serializable
data class SidebarLayout(val chats: Map<String, ChatPlace> = emptyMap()) {
    /**
     * The id [row]'s entry is under. A switch of agents gives a chat a new id while its entry stays
     * under the old one, so the newest member with an entry carries the place (`layoutChatId`,
     * `rail-chat-arrange.ts`).
     */
    fun entryId(row: ChatSummary): String =
        row.chainIds.lastOrNull { it.value in chats }?.value ?: row.id.value

    /** The part of the record this app reads, for changes made before the computer gave the whole one. */
    internal fun toRecord(): JsonObject = JsonObject(
        mapOf(
            CHATS to JsonObject(
                chats.mapValues { (_, place) ->
                    JsonObject(
                        listOfNotNull(
                            place.pinKey?.let { PIN_KEY to JsonPrimitive(it) },
                            place.archivedAt?.let { ARCHIVED_AT to JsonPrimitive(it) },
                        ).toMap(),
                    )
                },
            ),
        ),
    )

    companion object {
        internal fun read(record: JsonObject): SidebarLayout = SidebarLayout(
            record[CHATS].fields().mapNotNull { (id, raw) ->
                val entry = raw.fields().takeIf { it.isNotEmpty() } ?: return@mapNotNull null
                id to ChatPlace(
                    pinKey = entry.text(PIN_KEY)?.takeIf(OrderKey::isValid),
                    archivedAt = entry.number(ARCHIVED_AT)?.toLong(),
                )
            }.toMap(),
        )
    }
}

/** One change of a chat's place, applied to the stored record (`applySidebarOp`, `sidebar-layout/ops.ts`). */
internal sealed interface SidebarOp {
    val chatId: String

    /** Pins below [after], the last pin of the chat's project; null when it has none (`planChatPin`). */
    data class Pin(override val chatId: String, val after: String?) : SidebarOp

    data class Unpin(override val chatId: String) : SidebarOp

    data class Archive(override val chatId: String, val at: Long) : SidebarOp

    data class Restore(override val chatId: String) : SidebarOp

    /** [record] after this change, or [record] itself when it says so already. Fields it does not know stay. */
    fun applyTo(record: JsonObject): JsonObject {
        val chats = record[CHATS].fields()
        val entry = chats[chatId].fields()
        val place = SidebarLayout.read(record).chats[chatId] ?: ChatPlace()
        val next = when (this) {
            is Pin -> if (place.pinKey != null) return record else entry + (PIN_KEY to JsonPrimitive(OrderKey.after(after)))
            is Archive -> if (place.archivedAt != null) return record else entry + (ARCHIVED_AT to JsonPrimitive(at))
            is Unpin -> if (PIN_KEY !in entry) return record else entry - PIN_KEY
            is Restore -> if (ARCHIVED_AT !in entry) return record else entry - ARCHIVED_AT
        }
        val placed = if (next.isEmpty()) chats - chatId else chats + (chatId to JsonObject(next))
        return JsonObject(record + (CHATS to JsonObject(placed)))
    }
}

/** The stored value around the record: `{_version, data}` (`persistence` `stored` / `unwrap_stored`). */
internal object StoredLayout {
    private const val VERSION = "_version"
    private const val DATA = "data"

    /** The record in [stored], or null when the key is absent or holds a version this app cannot read. */
    fun record(stored: JsonElement): JsonObject? {
        val envelope = stored as? JsonObject ?: return null
        val record = (if (VERSION in envelope) envelope[DATA] else envelope) as? JsonObject ?: return null
        return record.takeIf { it.number("version") == 1.0 }
    }

    /** [record] in the envelope [stored] had. */
    fun wrap(stored: JsonElement, record: JsonObject): JsonObject {
        val envelope = (stored as? JsonObject)?.takeIf { VERSION in it } ?: JsonObject(mapOf(VERSION to JsonPrimitive(1)))
        return JsonObject(envelope + (DATA to record))
    }
}

/**
 * The fractional keys pins sort by (`sidebar-layout/order-key.ts`): base-62 digits, compared by
 * code unit, never ending in `0`.
 */
internal object OrderKey {
    private const val DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"

    fun isValid(key: String): Boolean = key.isNotEmpty() && !key.endsWith('0') && key.all { it in DIGITS }

    /** The key `keyBetween([lower], null)` gives: the middle of what is left above [lower]. */
    fun after(lower: String?): String {
        val key = lower.orEmpty()
        val room = key.indexOfFirst { it != DIGITS.last() }.takeIf { it >= 0 } ?: key.length
        val digit = if (room < key.length) DIGITS.indexOf(key[room]) else 0
        return key.take(room) + DIGITS[(digit + DIGITS.length + 1) / 2]
    }
}

private const val CHATS = "chats"
private const val PIN_KEY = "pinKey"
private const val ARCHIVED_AT = "archivedAt"

private fun JsonElement?.fields(): JsonObject = this as? JsonObject ?: JsonObject(emptyMap())

private fun JsonObject.text(name: String): String? = (this[name] as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull

private fun JsonObject.number(name: String): Double? = (this[name] as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull
