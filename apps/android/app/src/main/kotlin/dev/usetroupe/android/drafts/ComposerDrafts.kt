package dev.usetroupe.android.drafts

import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.ui.backBefore
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/** The words, chips and files are the same; the caret can be anywhere. */
internal fun ComposerDraft.sameAs(other: ComposerDraft): Boolean =
    text == other.text && tokens == other.tokens && attachments == other.attachments

/**
 * One stay of a composer with a draft. What is dictated belongs to the stay it began in, and it can come when the
 * composer has another draft already: [key] still says where it goes, with [host] as in [DraftKeeper.changed].
 */
class DraftStay {
    var key: DraftKey? = null
        private set
    var host: String? = null
        private set

    fun isOf(key: DraftKey, host: String? = key.hostId) {
        this.key = key
        this.host = host
    }
}

/**
 * The drafts of Home's composer. Words belong to the project the
 * composer was set to when they were typed, or to none on that computer, and stay there when Home is
 * set to another one. They go along only when the user picks another project in the composer, or typed
 * them on Home before it had one, and no draft waits there.
 */
class TargetDrafts(
    private val drafts: DraftKeeper,
    /** The computer the composer writes to now. */
    private val host: () -> String?,
    /** What the composer holds now, and [set] to show a kept draft in it. */
    private val field: () -> Field,
    private val set: (ComposerDraft) -> Unit,
) {
    data class Field(val projectId: String?, val draft: ComposerDraft, val hostId: String? = null) {
        val key: DraftKey get() = DraftKey.of(projectId, hostId)
    }

    /** What the words in the composer do as it turns to [to]. */
    private sealed interface Turn {
        val to: DraftKey

        /** They take the place of the draft that waits there. */
        data class Instead(override val to: DraftKey) : Turn

        /** They come from [from], unless a draft waits there. */
        data class Along(override val to: DraftKey, val from: DraftKey) : Turn
    }

    private var turn: Turn? = null

    /** Whose draft the composer holds; null until that one has been read. */
    private var key: DraftKey? = null
    private var last = ComposerDraft()
    private var restored: ComposerDraft? = null

    /** The composer holds words that did not only come back. */
    val typed: Boolean get() = field().draft.let { !it.isBlank && restored?.sameAs(it) != true }

    /** The composer is about to turn to [projectId] with a starter, in place of the draft that waits there. */
    fun replaced(projectId: String?) {
        turn = Turn.Instead(DraftKey.of(projectId, field().hostId))
    }

    /** The user picked [projectId] for the words in the composer, which is about to turn to it. */
    fun picked(projectId: String?) {
        val from = field().key
        val to = DraftKey.of(projectId, field().hostId)
        if (from == to) return
        leave()
        turn = Turn.Along(to, from)
    }

    /** The composer is about to turn to another project: what it holds stays here. */
    fun leave() {
        save(field())
        key = null
    }

    suspend fun keep(fields: Flow<Field>) = coroutineScope {
        launch { drafts.rewritten.collect { reread(it) } }
        fields.collect { follow(it) }
    }

    private suspend fun follow(now: Field) {
        val how = turn?.takeIf { it.to == now.key }
        turn = null
        if (now.key == key) return save(now)
        val waiting = drafts.load(now.key)
        // Typed or moved on while the disk was read: that state comes next, or is this one.
        val field = field()
        if (field.key != now.key) return
        val shown = when {
            waiting == null || how is Turn.Instead -> field.draft
            how is Turn.Along -> waiting
            else -> waiting.backBefore(field.draft)
        }
        if (how is Turn.Along && waiting == null) drafts.changed(how.from, ComposerDraft())
        // The computer is known now, and it is the one the words are for.
        val nameless = key == DraftKey.Home && now.key is DraftKey.HomeOn
        key = now.key
        last = waiting ?: ComposerDraft()
        restored = waiting
        save(field.copy(draft = shown))
        if (nameless) drafts.changed(DraftKey.Home, ComposerDraft())
        if (shown != field.draft) set(shown)
    }

    private fun save(now: Field) {
        if (now.key != key || now.draft.sameAs(last)) return
        drafts.changed(now.key, now.draft, host())
        last = now.draft
    }

    private suspend fun reread(changed: DraftKey) {
        val now = drafts.load(changed) ?: ComposerDraft()
        if (changed != key) return
        last = now
        restored = now
        set(now)
    }
}
