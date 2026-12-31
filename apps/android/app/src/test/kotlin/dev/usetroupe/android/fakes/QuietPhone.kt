package dev.usetroupe.android.fakes

import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.platform.Phone
import dev.usetroupe.android.ui.MediaSource

/** A phone that does nothing with what it is asked. */
object QuietPhone : Phone {
    override fun copy(text: String, secret: Boolean) = Unit

    override fun pastedText(): String? = null

    override fun share(text: String) = Unit

    override suspend fun share(item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?) = true

    override suspend fun save(item: ReplyMediaItem, open: suspend (url: String) -> MediaSource?) = true

    override fun say(line: String) = Unit

    override val cameraAllowed = false

    override fun openAppSettings() = Unit

    override fun openNotificationSettings() = Unit

    override fun openUrl(url: String) = Unit

    override fun openSignIn(url: String) = Unit

    override fun closeSignIn() = Unit

    override fun followTheme(darkStatusBar: Boolean, darkNavigationBar: Boolean) = Unit
}
