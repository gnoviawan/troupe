package dev.usetroupe.android.platform

import dev.usetroupe.android.feature.chat.transcript.media.ReplyMediaItem
import dev.usetroupe.android.ui.ReplyMediaLoader

/** How [Phone.save] went. [NotAllowed]: the person does not let the app add to their pictures. */
enum class SaveResult { Saved, Failed, NotAllowed }

/** What the screens ask of the phone around the app. It belongs to the window, so no screen model may keep it. */
interface Phone {
    /** Puts [text] in the clipboard. A [secret] is hidden in the preview the system shows and kept out of a keyboard's history. */
    fun copy(text: String, secret: Boolean = false)

    /** The text in the clipboard. Read only on a tap: the system tells the person that it was. */
    fun pastedText(): String?

    /** Offers [text] to the other apps. */
    fun share(text: String)

    /** Offers the file of [item], whose bytes [loader] has, to the other apps; false when it cannot be had or nothing takes it. */
    suspend fun share(item: ReplyMediaItem, loader: ReplyMediaLoader): Boolean

    /** Puts the file of [item] with the person's own pictures, videos or music. */
    suspend fun save(item: ReplyMediaItem, loader: ReplyMediaLoader): SaveResult

    /** Says [line] over everything for a moment. */
    fun say(line: String)

    /** The person let the app use the camera. */
    val cameraAllowed: Boolean

    /** The page in the phone's settings with what this app may do. */
    fun openAppSettings()

    /** The page in the phone's settings with this app's notifications. */
    fun openNotificationSettings()

    /** Opens [url] in the app the person has for it. */
    fun openUrl(url: String)

    /** Opens a sign-in page over the app, in the browser the person is signed in with. */
    fun openSignIn(url: String)

    /** Puts the app in front again, over the page of [openSignIn]. */
    fun closeSignIn()

    /** The app is [dark], and the icons in the bars of the phone stand on something dark: the app itself, or a scrim. */
    fun followTheme(dark: Boolean, darkStatusBar: Boolean, darkNavigationBar: Boolean)
}
