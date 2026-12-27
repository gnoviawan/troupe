package dev.usetroupe.android.drafts

import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.ui.backBefore
import kotlinx.coroutines.flow.Flow

/** The words, chips and files are the same; the caret can be anywhere. */
private fun ComposerDraft.sameAs(other: ComposerDraft): Boolean =
    text == other.text && tokens == other.tokens && attachments == other.attachments

/** What a chat's composer holds, and whose draft it is. */
data class ChatField(
    /** Null while the chat's own draft has not been read, so nothing is saved over it. */
    val key: DraftKey?,
    val draft: ComposerDraft,
    /** The field holds a sent message for Edit and resend: not the chat's draft. */
    val editing: Boolean,
)

/** Saves each state of the chat composer in [fields]; after an edit, [restore] puts the chat's own draft back. */
suspend fun DraftKeeper.keep(fields: Flow<ChatField>, restore: (DraftKey, ComposerDraft) -> Unit) {
    var edited: DraftKey? = null
    fields.collect { (key, draft, editing) ->
        when {
            key == null -> Unit
            editing -> edited = key
            edited == key -> {
                edited = null
                val own = load(key)
                if (own != null) restore(key, own) else changed(key, draft)
            }
            else -> changed(key, draft)
        }
    }
}

/**
 * The drafts of the one composer that Home and New chat share: one for each project it is set to,
 * and one for no project. Words typed before the user picks the project go along to it, unless a
 * draft waits there. A draft that only came back stays with the project it was typed for.
 */
class TargetDrafts(
    private val drafts: DraftKeeper,
    /** What the composer holds now, and [set] to change it. */
    private val field: () -> Field,
    private val set: (ComposerDraft) -> Unit,
) {
    data class Field(val projectId: String?, val draft: ComposerDraft) {
        val key: DraftKey get() = keyOf(projectId)
    }

    private enum class Given { Instead, After }

    private var given: Pair<DraftKey, Given>? = null

    /** The composer is about to turn to [projectId] with a starter, in place of the draft that waits there. */
    fun replaced(projectId: String?) {
        given = keyOf(projectId) to Given.Instead
    }

    /** The composer is about to turn to [projectId] with something picked, which goes after the draft that waits there. */
    fun joined(projectId: String?) {
        given = keyOf(projectId) to Given.After
    }

    suspend fun keep(fields: Flow<Field>) {
        var key: DraftKey? = null
        var last = ComposerDraft()
        var restored: ComposerDraft? = null
        fields.collect { now ->
            val how = given?.takeIf { it.first == now.key }?.second
            given = null
            if (now.key == key) {
                if (!now.draft.sameAs(last)) drafts.changed(now.key, now.draft)
                last = now.draft
                return@collect
            }
            val from = key
            val typed = !last.isBlank && restored?.sameAs(last) != true
            val waiting = drafts.load(now.key)
            // Typed or moved on while the disk was read: that state comes next, or is this one.
            val field = field()
            if (field.key != now.key) return@collect
            val shown = when {
                how == Given.Instead || waiting == null && (how != null || from == null || typed) -> field.draft
                how == Given.After -> waiting?.backBefore(field.draft) ?: field.draft
                waiting != null && from == null -> waiting.backBefore(field.draft)
                else -> waiting ?: ComposerDraft()
            }
            // The words went along, so they no longer wait where they were typed.
            if (from != null && typed && (waiting == null || how != null)) drafts.changed(from, ComposerDraft())
            key = now.key
            last = shown
            restored = waiting?.takeIf { it.sameAs(shown) }
            if (restored == null) drafts.changed(now.key, shown)
            if (shown != field.draft) set(shown)
        }
    }

    private companion object {
        fun keyOf(projectId: String?): DraftKey = projectId?.let { DraftKey.Project(it) } ?: DraftKey.Home
    }
}
