package dev.usetroupe.android.notifications

/** Notifications on the phone; a seam so tests see what would be shown. */
interface NoticeBoard {
    /** The phone lets this app show notifications. */
    val allowed: Boolean

    /** Replaces the standing one with the same key; [quiet] does that without a new sound. */
    fun show(notice: Notice, quiet: Boolean = false)

    fun clear(key: NoticeKey)

    /** What the person sees now, also from before the app's process started. */
    fun standing(): List<NoticeKey>
}
