package dev.usetroupe.android.fakes

import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.platform.Phone
import dev.usetroupe.android.platform.SaveResult
import dev.usetroupe.android.ui.ReplyMediaLoader

/** A phone that does nothing with what it is asked. */
object QuietPhone : Phone {
    override fun copy(text: String, secret: Boolean) = Unit

    override fun pastedText(): String? = null

    override fun share(text: String) = Unit

    override suspend fun share(item: ReplyMediaItem, loader: ReplyMediaLoader) = true

    override suspend fun save(item: ReplyMediaItem, loader: ReplyMediaLoader) = SaveResult.Saved

    override fun say(line: String) = Unit

    override val cameraAllowed = false

    override fun openAppSettings() = Unit

    override fun openNotificationSettings() = Unit

    override fun openUrl(url: String) = Unit

    override fun openSignIn(url: String) = Unit

    override fun closeSignIn() = Unit

    override fun followTheme(dark: Boolean, darkStatusBar: Boolean, darkNavigationBar: Boolean) = Unit
}
